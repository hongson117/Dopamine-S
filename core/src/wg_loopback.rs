//! Built-in userspace WireGuard loopback reflector (`127.0.0.1:51820`).
//!
//! Compatible with SideStore's `em_proxy` / `SideStore.conf` and `Loopback.conf`
//! so official App Store WireGuard (`id1441195209`, iOS 15+) works 100% locally
//! without any external VPS, Network Extension entitlement, or third-party VPN app.
//!
//! Protocol: WireGuard `Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s` (no PSK).
//! Every decrypted IPv4 packet is returned with its source and destination IPv4
//! addresses swapped (checksum-preserving for IPv4, TCP, and UDP).

use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305};
use ring::constant_time::verify_slices_are_equal;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Value};

pub const DEFAULT_ADDR: &str = "127.0.0.1:51820";

/// Public `em_proxy` / `SideStore.conf` keypair (only ever carries localhost `127.0.0.1` loopback traffic).
const SERVER_PRIVATE_B64: &str = "UI+sCDEketXDq6vOAidLe0mYiHogMh1TA2zg3CqlxEA=";
const CLIENT_PUBLIC_B64: &str = "ow01dGyrgRSrjln9bGb6fx0FwY5XKSVMTaoKQ2GDSkM=";

/// WireGuard `.conf` imported by the official App Store WireGuard app.
pub const LOOPBACK_CONF: &str = "[Interface]\n\
PrivateKey = AIIeeUDvk3NeAFJ9BWCQvPJize/9WZibMnGJ/0rt5k4=\n\
Address = 10.7.0.10/24\n\
\n\
[Peer]\n\
PublicKey = kHDoekeYhBvfW9a9UQ+UCmpbG423eejTjcjW+DT+JF0=\n\
AllowedIPs = 10.7.0.1/32\n\
Endpoint = 127.0.0.1:51820\n";

const CONSTRUCTION: &[u8] = b"Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s";
const IDENTIFIER: &[u8] = b"WireGuard v1 zx2c4 Jason@zx2c4.com";
const LABEL_MAC1: &[u8] = b"mac1----";
const PSK: [u8; 32] = [0u8; 32];

const MSG_INITIATION: u8 = 1;
const MSG_RESPONSE: u8 = 2;
const MSG_DATA: u8 = 4;

const TAI64_BASE: u64 = 0x4000_0000_0000_000A;
const SESSION_LIFE: Duration = Duration::from_secs(300);
const SESSIONS_KEPT: usize = 16;
const INITIATE_EVERY: Duration = Duration::from_secs(2);
const BIND_RETRY: Duration = Duration::from_secs(3);

// ============================================================================
// RFC 7693 BLAKE2s (unkeyed 32-byte digest, keyed 16-byte MAC1, HMAC-BLAKE2s)
// ============================================================================

const BLAKE2S_IV: [u32; 8] = [
    0x6A09_E667, 0xBB67_AE85, 0x3C6E_F372, 0xA54F_F53A,
    0x510E_527F, 0x9B05_688C, 0x1F83_D9AB, 0x5BE0_CD19,
];

const BLAKE2S_SIGMA: [[usize; 16]; 10] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
];

#[inline]
fn blake2s_g(v: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize, x: u32, y: u32) {
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
    v[d] = (v[d] ^ v[a]).rotate_right(16);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(12);
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
    v[d] = (v[d] ^ v[a]).rotate_right(8);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(7);
}

fn blake2s_compress(h: &mut [u32; 8], block: &[u8; 64], t: u64, last: bool) {
    let mut m = [0u32; 16];
    for i in 0..16 {
        m[i] = u32::from_le_bytes([
            block[4 * i],
            block[4 * i + 1],
            block[4 * i + 2],
            block[4 * i + 3],
        ]);
    }
    let mut v = [0u32; 16];
    v[..8].copy_from_slice(h);
    v[8..16].copy_from_slice(&BLAKE2S_IV);
    v[12] ^= t as u32;
    v[13] ^= (t >> 32) as u32;
    if last {
        v[14] = !v[14];
    }
    for s in &BLAKE2S_SIGMA {
        blake2s_g(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
        blake2s_g(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
        blake2s_g(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
        blake2s_g(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
        blake2s_g(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
        blake2s_g(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
        blake2s_g(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
        blake2s_g(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
    }
    for i in 0..8 {
        h[i] ^= v[i] ^ v[i + 8];
    }
}

fn blake2s_raw(key: &[u8], data: &[u8], out_len: usize) -> [u8; 32] {
    debug_assert!(key.len() <= 32 && (1..=32).contains(&out_len));
    let mut h = BLAKE2S_IV;
    h[0] ^= 0x0101_0000 ^ ((key.len() as u32) << 8) ^ (out_len as u32);

    let mut buf = [0u8; 64];
    let mut buf_len = 0usize;
    let mut t = 0u64;

    if !key.is_empty() {
        buf[..key.len()].copy_from_slice(key);
        buf_len = 64;
    }

    for &b in data {
        if buf_len == 64 {
            t += 64;
            blake2s_compress(&mut h, &buf, t, false);
            buf = [0u8; 64];
            buf_len = 0;
        }
        buf[buf_len] = b;
        buf_len += 1;
    }

    t += buf_len as u64;
    blake2s_compress(&mut h, &buf, t, true);

    let mut out = [0u8; 32];
    for i in 0..8 {
        out[4 * i..4 * i + 4].copy_from_slice(&h[i].to_le_bytes());
    }
    out
}

fn hash(parts: &[&[u8]]) -> [u8; 32] {
    let mut total = Vec::new();
    for p in parts {
        total.extend_from_slice(p);
    }
    blake2s_raw(&[], &total, 32)
}

fn mac16(key: &[u8; 32], data: &[u8]) -> [u8; 16] {
    let full = blake2s_raw(key, data, 16);
    let mut out = [0u8; 16];
    out.copy_from_slice(&full[..16]);
    out
}

fn hmac_blake2s(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let kh = blake2s_raw(&[], key, 32);
        k_block[..32].copy_from_slice(&kh);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = Vec::with_capacity(64 + data.len());
    for b in k_block {
        ipad.push(b ^ 0x36);
    }
    ipad.extend_from_slice(data);
    let inner = blake2s_raw(&[], &ipad, 32);

    let mut opad = [0u8; 96];
    for i in 0..64 {
        opad[i] = k_block[i] ^ 0x5c;
    }
    opad[64..96].copy_from_slice(&inner);
    blake2s_raw(&[], &opad, 32)
}

fn kdf1(key: &[u8; 32], input: &[u8]) -> [u8; 32] {
    let t0 = hmac_blake2s(key, input);
    hmac_blake2s(&t0, &[1u8])
}

fn kdf2(key: &[u8; 32], input: &[u8]) -> ([u8; 32], [u8; 32]) {
    let t0 = hmac_blake2s(key, input);
    let t1 = hmac_blake2s(&t0, &[1u8]);
    let mut buf = [0u8; 33];
    buf[..32].copy_from_slice(&t1);
    buf[32] = 2u8;
    let t2 = hmac_blake2s(&t0, &buf);
    (t1, t2)
}

fn kdf3(key: &[u8; 32], input: &[u8]) -> ([u8; 32], [u8; 32], [u8; 32]) {
    let t0 = hmac_blake2s(key, input);
    let t1 = hmac_blake2s(&t0, &[1u8]);
    let mut buf = [0u8; 33];
    buf[..32].copy_from_slice(&t1);
    buf[32] = 2u8;
    let t2 = hmac_blake2s(&t0, &buf);
    buf[..32].copy_from_slice(&t2);
    buf[32] = 3u8;
    let t3 = hmac_blake2s(&t0, &buf);
    (t1, t2, t3)
}

// ============================================================================
// RFC 7748 X25519 (constant-time TweetNaCl 16-limb Montgomery ladder)
// ============================================================================

type Gf = [i64; 16];

fn gf_car(o: &mut Gf) {
    for i in 0..16 {
        o[i] += 1 << 16;
        let c = o[i] >> 16;
        if i < 15 {
            o[i + 1] += c - 1;
        } else {
            o[0] += 38 * (c - 1);
        }
        o[i] -= c << 16;
    }
}

fn gf_sel(p: &mut Gf, q: &mut Gf, b: i64) {
    let c = !(b - 1);
    for i in 0..16 {
        let t = c & (p[i] ^ q[i]);
        p[i] ^= t;
        q[i] ^= t;
    }
}

fn gf_unpack(n: &[u8; 32]) -> Gf {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = (n[2 * i] as i64) + ((n[2 * i + 1] as i64) << 8);
    }
    o[15] &= 0x7fff;
    o
}

fn gf_pack(n: &Gf) -> [u8; 32] {
    let mut t = *n;
    gf_car(&mut t);
    gf_car(&mut t);
    gf_car(&mut t);
    let mut m = [0i64; 16];
    for _ in 0..2 {
        m[0] = t[0] - 0xffed;
        for i in 1..15 {
            m[i] = t[i] - 0xffff - ((m[i - 1] >> 16) & 1);
            m[i - 1] &= 0xffff;
        }
        m[15] = t[15] - 0x7fff - ((m[14] >> 16) & 1);
        let b = (m[15] >> 16) & 1;
        m[14] &= 0xffff;
        gf_sel(&mut t, &mut m, 1 - b);
    }
    let mut o = [0u8; 32];
    for i in 0..16 {
        o[2 * i] = (t[i] & 0xff) as u8;
        o[2 * i + 1] = ((t[i] >> 8) & 0xff) as u8;
    }
    o
}

fn gf_add(a: &Gf, b: &Gf) -> Gf {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = a[i] + b[i];
    }
    o
}

fn gf_sub(a: &Gf, b: &Gf) -> Gf {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = a[i] - b[i];
    }
    o
}

fn gf_mul(a: &Gf, b: &Gf) -> Gf {
    let mut t = [0i64; 31];
    for i in 0..16 {
        for j in 0..16 {
            t[i + j] += a[i] * b[j];
        }
    }
    for i in 0..15 {
        t[i] += 38 * t[i + 16];
    }
    let mut o = [0i64; 16];
    o.copy_from_slice(&t[..16]);
    gf_car(&mut o);
    gf_car(&mut o);
    o
}

fn gf_sq(a: &Gf) -> Gf {
    gf_mul(a, a)
}

fn gf_inv(i: &Gf) -> Gf {
    let mut c = *i;
    for a in (0..=253).rev() {
        c = gf_sq(&c);
        if a != 2 && a != 4 {
            c = gf_mul(&c, i);
        }
    }
    c
}

fn x25519(scalar: &[u8; 32], point: &[u8; 32]) -> [u8; 32] {
    let mut z = *scalar;
    z[0] &= 248;
    z[31] &= 127;
    z[31] |= 64;

    let x = gf_unpack(point);
    let mut a = [0i64; 16];
    let mut b = x;
    let mut c = [0i64; 16];
    let mut d = [0i64; 16];
    a[0] = 1;
    d[0] = 1;

    let mut _121665 = [0i64; 16];
    _121665[0] = 0xdb41;
    _121665[1] = 1;

    for i in (0..=254).rev() {
        let r = ((z[i >> 3] >> (i & 7)) & 1) as i64;
        gf_sel(&mut a, &mut b, r);
        gf_sel(&mut c, &mut d, r);
        let e = gf_add(&a, &c);
        a = gf_sub(&a, &c);
        c = gf_add(&b, &d);
        b = gf_sub(&b, &d);
        d = gf_sq(&e);
        let f = gf_sq(&a);
        a = gf_mul(&c, &a);
        c = gf_mul(&b, &e);
        let e = gf_add(&a, &c);
        a = gf_sub(&a, &c);
        b = gf_sq(&a);
        c = gf_sub(&d, &f);
        a = gf_mul(&c, &_121665);
        a = gf_add(&a, &d);
        c = gf_mul(&c, &a);
        a = gf_mul(&d, &f);
        d = gf_mul(&b, &x);
        b = gf_sq(&e);
        gf_sel(&mut a, &mut b, r);
        gf_sel(&mut c, &mut d, r);
    }

    let inv = gf_inv(&c);
    let out = gf_mul(&a, &inv);
    gf_pack(&out)
}

fn x25519_basepoint(scalar: &[u8; 32]) -> [u8; 32] {
    let mut base = [0u8; 32];
    base[0] = 9;
    x25519(scalar, &base)
}

// ============================================================================
// AEAD + random + TAI64N helpers
// ============================================================================

fn aead_seal(key: &[u8; 32], counter: u64, plain: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
    let unbound = UnboundKey::new(&CHACHA20_POLY1305, key).ok()?;
    let k = LessSafeKey::new(unbound);
    let mut nonce_bytes = [0u8; 12];
    nonce_bytes[4..12].copy_from_slice(&counter.to_le_bytes());
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut buf = plain.to_vec();
    k.seal_in_place_append_tag(nonce, Aad::from(aad), &mut buf).ok()?;
    Some(buf)
}

fn aead_open(key: &[u8; 32], counter: u64, sealed: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < 16 {
        return None;
    }
    let unbound = UnboundKey::new(&CHACHA20_POLY1305, key).ok()?;
    let k = LessSafeKey::new(unbound);
    let mut nonce_bytes = [0u8; 12];
    nonce_bytes[4..12].copy_from_slice(&counter.to_le_bytes());
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut buf = sealed.to_vec();
    let plain = k.open_in_place(nonce, Aad::from(aad), &mut buf).ok()?;
    Some(plain.to_vec())
}

fn random_bytes<const N: usize>(rng: &SystemRandom) -> [u8; N] {
    let mut out = [0u8; N];
    let _ = rng.fill(&mut out);
    out
}

fn tai64n_now(last: &mut [u8; 12]) -> [u8; 12] {
    let dur = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let mut out = [0u8; 12];
    out[..8].copy_from_slice(&(TAI64_BASE.wrapping_add(dur.as_secs())).to_be_bytes());
    out[8..12].copy_from_slice(&dur.subsec_nanos().to_be_bytes());
    if out <= *last {
        // Strictly monotonic even on coarse clocks or back-to-back calls.
        let mut secs = u64::from_be_bytes(last[..8].try_into().unwrap());
        let mut nanos = u32::from_be_bytes(last[8..12].try_into().unwrap()).wrapping_add(1);
        if nanos >= 1_000_000_000 {
            nanos = 0;
            secs = secs.wrapping_add(1);
        }
        out[..8].copy_from_slice(&secs.to_be_bytes());
        out[8..12].copy_from_slice(&nanos.to_be_bytes());
    }
    *last = out;
    out
}

fn decode_key32(b64: &str) -> [u8; 32] {
    let raw = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .expect("valid base64 wireguard key");
    let mut out = [0u8; 32];
    out.copy_from_slice(&raw[..32]);
    out
}

// ============================================================================
// WireGuard Reflector state machine + UDP server loop
// ============================================================================

struct Session {
    peer_index: [u8; 4],
    send_key: [u8; 32],
    recv_key: [u8; 32],
    send_counter: u64,
    created: Instant,
}

impl Session {
    fn seal_packet(&mut self, plain: &[u8]) -> Option<Vec<u8>> {
        let counter = self.send_counter;
        self.send_counter = self.send_counter.wrapping_add(1);
        let enc = aead_seal(&self.send_key, counter, plain, &[])?;
        let mut msg = Vec::with_capacity(16 + enc.len());
        msg.extend_from_slice(&[MSG_DATA, 0, 0, 0]);
        msg.extend_from_slice(&self.peer_index);
        msg.extend_from_slice(&counter.to_le_bytes());
        msg.extend_from_slice(&enc);
        Some(msg)
    }
}

struct PendingHandshake {
    local_index: [u8; 4],
    ck: [u8; 32],
    h: [u8; 32],
    ephemeral_priv: [u8; 32],
    sent_at: Instant,
}

struct SharedStatus {
    bound: bool,
    local_addr: Option<SocketAddr>,
    error: Option<String>,
    last_seen: Option<Instant>,
    reflected: u64,
}

struct ReflectorCore {
    static_priv: [u8; 32],
    static_pub: [u8; 32],
    peer_pub: [u8; 32],
    static_dh: [u8; 32],
    c0: [u8; 32],
    mac1_in: [u8; 32],
    mac1_out: [u8; 32],
    h_as_responder: [u8; 32],
    h_as_initiator: [u8; 32],
    sessions: HashMap<[u8; 4], Session>,
    pending: Option<PendingHandshake>,
    last_client_ts: [u8; 12],
    last_our_ts: [u8; 12],
    rng: SystemRandom,
}

impl ReflectorCore {
    fn new(server_priv: [u8; 32], peer_pub: [u8; 32]) -> Self {
        let static_pub = x25519_basepoint(&server_priv);
        let static_dh = x25519(&server_priv, &peer_pub);
        let c0 = hash(&[CONSTRUCTION]);
        let h0 = hash(&[&c0, IDENTIFIER]);
        let mac1_in = hash(&[LABEL_MAC1, &static_pub]);
        let mac1_out = hash(&[LABEL_MAC1, &peer_pub]);
        let h_as_responder = hash(&[&h0, &static_pub]);
        let h_as_initiator = hash(&[&h0, &peer_pub]);
        Self {
            static_priv: server_priv,
            static_pub,
            peer_pub,
            static_dh,
            c0,
            mac1_in,
            mac1_out,
            h_as_responder,
            h_as_initiator,
            sessions: HashMap::new(),
            pending: None,
            last_client_ts: [0u8; 12],
            last_our_ts: [0u8; 12],
            rng: SystemRandom::new(),
        }
    }

    fn alloc_index(&self) -> [u8; 4] {
        loop {
            let idx: [u8; 4] = random_bytes(&self.rng);
            if idx != [0, 0, 0, 0] && !self.sessions.contains_key(&idx) {
                return idx;
            }
        }
    }

    fn keep_session(&mut self, index: [u8; 4], session: Session) {
        let now = Instant::now();
        self.sessions
            .retain(|_, s| now.duration_since(s.created) < SESSION_LIFE);
        while self.sessions.len() >= SESSIONS_KEPT {
            if let Some(oldest) = self
                .sessions
                .iter()
                .min_by_key(|(_, s)| s.created)
                .map(|(k, _)| *k)
            {
                self.sessions.remove(&oldest);
            } else {
                break;
            }
        }
        self.sessions.insert(index, session);
    }

    /// Handles one incoming UDP WireGuard datagram and returns `(reply, decrypted_data, reflected)`.
    fn handle(&mut self, m: &[u8]) -> (Option<Vec<u8>>, bool, bool) {
        if m.len() < 4 || m[1] != 0 || m[2] != 0 || m[3] != 0 {
            return (None, false, false);
        }
        match m[0] {
            MSG_INITIATION if m.len() == 148 => (self.on_initiation(m), false, false),
            MSG_RESPONSE if m.len() == 92 => (self.on_response(m), false, false),
            MSG_DATA if m.len() >= 32 => self.on_data(m),
            _ => (None, false, false),
        }
    }

    fn on_initiation(&mut self, m: &[u8]) -> Option<Vec<u8>> {
        let expected_mac = mac16(&self.mac1_in, &m[..116]);
        if verify_slices_are_equal(&expected_mac, &m[116..132]).is_err() {
            return None;
        }
        let mut sender = [0u8; 4];
        sender.copy_from_slice(&m[4..8]);
        let mut e_i = [0u8; 32];
        e_i.copy_from_slice(&m[8..40]);

        let ck = kdf1(&self.c0, &e_i);
        let h = hash(&[&self.h_as_responder, &e_i]);
        let (ck, k) = kdf2(&ck, &x25519(&self.static_priv, &e_i));
        let s_i = aead_open(&k, 0, &m[40..88], &h)?;
        if s_i.len() != 32 || verify_slices_are_equal(&s_i, &self.peer_pub).is_err() {
            return None;
        }
        let h = hash(&[&h, &m[40..88]]);
        let (ck, k) = kdf2(&ck, &self.static_dh);
        let stamp = aead_open(&k, 0, &m[88..116], &h)?;
        if stamp.len() != 12 {
            return None;
        }
        let mut ts = [0u8; 12];
        ts.copy_from_slice(&stamp);
        if ts <= self.last_client_ts {
            return None;
        }
        self.last_client_ts = ts;
        let h = hash(&[&h, &m[88..116]]);

        let eph_priv: [u8; 32] = random_bytes(&self.rng);
        let e_r = x25519_basepoint(&eph_priv);
        let ck = kdf1(&ck, &e_r);
        let h = hash(&[&h, &e_r]);
        let ck = kdf1(&ck, &x25519(&eph_priv, &e_i));
        let ck = kdf1(&ck, &x25519(&eph_priv, &self.peer_pub));
        let (ck, tau, k) = kdf3(&ck, &PSK);
        let h = hash(&[&h, &tau]);
        let empty = aead_seal(&k, 0, &[], &h)?;
        let index = self.alloc_index();

        let mut msg = Vec::with_capacity(92);
        msg.extend_from_slice(&[MSG_RESPONSE, 0, 0, 0]);
        msg.extend_from_slice(&index);
        msg.extend_from_slice(&sender);
        msg.extend_from_slice(&e_r);
        msg.extend_from_slice(&empty);
        let mac = mac16(&self.mac1_out, &msg);
        msg.extend_from_slice(&mac);
        msg.extend_from_slice(&[0u8; 16]);

        let (t_recv, t_send) = kdf2(&ck, &[]);
        self.keep_session(
            index,
            Session {
                peer_index: sender,
                send_key: t_send,
                recv_key: t_recv,
                send_counter: 0,
                created: Instant::now(),
            },
        );
        Some(msg)
    }

    fn initiate(&mut self) -> Option<Vec<u8>> {
        let now = Instant::now();
        if let Some(p) = &self.pending {
            if now.duration_since(p.sent_at) < INITIATE_EVERY {
                return None;
            }
        }
        let eph_priv: [u8; 32] = random_bytes(&self.rng);
        let e_i = x25519_basepoint(&eph_priv);
        let ck = kdf1(&self.c0, &e_i);
        let h = hash(&[&self.h_as_initiator, &e_i]);
        let (ck, k) = kdf2(&ck, &x25519(&eph_priv, &self.peer_pub));
        let enc_static = aead_seal(&k, 0, &self.static_pub, &h)?;
        let h = hash(&[&h, &enc_static]);
        let (ck, k) = kdf2(&ck, &self.static_dh);
        let ts = tai64n_now(&mut self.last_our_ts);
        let enc_ts = aead_seal(&k, 0, &ts, &h)?;
        let h = hash(&[&h, &enc_ts]);
        let index = self.alloc_index();

        let mut msg = Vec::with_capacity(148);
        msg.extend_from_slice(&[MSG_INITIATION, 0, 0, 0]);
        msg.extend_from_slice(&index);
        msg.extend_from_slice(&e_i);
        msg.extend_from_slice(&enc_static);
        msg.extend_from_slice(&enc_ts);
        let mac = mac16(&self.mac1_out, &msg);
        msg.extend_from_slice(&mac);
        msg.extend_from_slice(&[0u8; 16]);

        self.pending = Some(PendingHandshake {
            local_index: index,
            ck,
            h,
            ephemeral_priv: eph_priv,
            sent_at: now,
        });
        Some(msg)
    }

    fn on_response(&mut self, m: &[u8]) -> Option<Vec<u8>> {
        let pending = self.pending.as_ref()?;
        if m[8..12] != pending.local_index {
            return None;
        }
        let expected_mac = mac16(&self.mac1_in, &m[..60]);
        if verify_slices_are_equal(&expected_mac, &m[60..76]).is_err() {
            return None;
        }
        let pending = self.pending.take()?;
        let mut peer_idx = [0u8; 4];
        peer_idx.copy_from_slice(&m[4..8]);
        let mut e_r = [0u8; 32];
        e_r.copy_from_slice(&m[12..44]);

        let ck = kdf1(&pending.ck, &e_r);
        let h = hash(&[&pending.h, &e_r]);
        let ck = kdf1(&ck, &x25519(&pending.ephemeral_priv, &e_r));
        let ck = kdf1(&ck, &x25519(&self.static_priv, &e_r));
        let (ck, tau, k) = kdf3(&ck, &PSK);
        let h = hash(&[&h, &tau]);
        aead_open(&k, 0, &m[44..60], &h)?;

        let (t_send, t_recv) = kdf2(&ck, &[]);
        let mut session = Session {
            peer_index: peer_idx,
            send_key: t_send,
            recv_key: t_recv,
            send_counter: 0,
            created: Instant::now(),
        };
        let keepalive = session.seal_packet(&[]);
        self.keep_session(pending.local_index, session);
        keepalive
    }

    fn on_data(&mut self, m: &[u8]) -> (Option<Vec<u8>>, bool, bool) {
        let mut idx = [0u8; 4];
        idx.copy_from_slice(&m[4..8]);
        let counter = u64::from_le_bytes(m[8..16].try_into().unwrap());
        let Some(session) = self.sessions.get_mut(&idx) else {
            return (self.initiate(), false, false);
        };
        let Some(mut plain) = aead_open(&session.recv_key, counter, &m[16..], &[]) else {
            return (None, false, false);
        };
        if plain.len() < 20 || (plain[0] >> 4) != 4 {
            return (None, true, false);
        }
        // Swap IPv4 source (bytes 12..16) and destination (bytes 16..20).
        // Addition in IPv4/TCP/UDP one's-complement checksums is commutative, so checksums stay valid.
        let src = [plain[12], plain[13], plain[14], plain[15]];
        let dst = [plain[16], plain[17], plain[18], plain[19]];
        plain[12..16].copy_from_slice(&dst);
        plain[16..20].copy_from_slice(&src);
        let reply = session.seal_packet(&plain);
        (reply, true, true)
    }
}

pub struct ReflectorHandle {
    stop: Arc<AtomicBool>,
    rebind_requested: Arc<AtomicBool>,
    bind_generation: Arc<AtomicU64>,
    status: Arc<Mutex<SharedStatus>>,
    thread: Option<JoinHandle<()>>,
}

impl ReflectorHandle {
    pub fn spawn(bind_addr: &str) -> Self {
        let bind_addr = bind_addr.to_string();
        let stop = Arc::new(AtomicBool::new(false));
        let rebind_requested = Arc::new(AtomicBool::new(false));
        let bind_generation = Arc::new(AtomicU64::new(0));
        let status = Arc::new(Mutex::new(SharedStatus {
            bound: false,
            local_addr: None,
            error: None,
            last_seen: None,
            reflected: 0,
        }));

        let stop_c = stop.clone();
        let rebind_c = rebind_requested.clone();
        let bind_gen_c = bind_generation.clone();
        let status_c = status.clone();

        let handle = thread::Builder::new()
            .name("wg-loopback".to_string())
            .spawn(move || {
                let server_priv = decode_key32(SERVER_PRIVATE_B64);
                let peer_pub = decode_key32(CLIENT_PUBLIC_B64);
                let mut core = ReflectorCore::new(server_priv, peer_pub);
                let mut sock: Option<UdpSocket> = None;
                let mut buf = [0u8; 65536];

                while !stop_c.load(Ordering::Relaxed) {
                    if rebind_c.swap(false, Ordering::AcqRel) && !bind_addr.ends_with(":0") {
                        // iOS can silently invalidate UDP sockets across background suspension; rebind cleanly
                        // while preserving active WireGuard sessions in `core`.
                        sock = None;
                    }
                    if sock.is_none() {
                        match UdpSocket::bind(&bind_addr) {
                            Ok(s) => {
                                let _ = s.set_read_timeout(Some(Duration::from_millis(120)));
                                let local = s.local_addr().ok();
                                if let Ok(mut st) = status_c.lock() {
                                    st.bound = true;
                                    st.local_addr = local;
                                    st.error = None;
                                }
                                bind_gen_c.fetch_add(1, Ordering::Release);
                                sock = Some(s);
                            }
                            Err(e) => {
                                if let Ok(mut st) = status_c.lock() {
                                    st.bound = false;
                                    st.local_addr = None;
                                    st.error = Some(format!("{bind_addr} đang bận hoặc chưa mở được: {e}"));
                                }
                                let steps = (BIND_RETRY.as_millis() / 100).max(1);
                                for _ in 0..steps {
                                    if stop_c.load(Ordering::Relaxed) || rebind_c.swap(false, Ordering::Relaxed) {
                                        break;
                                    }
                                    thread::sleep(Duration::from_millis(100));
                                }
                                continue;
                            }
                        }
                    }

                    let Some(s) = sock.as_ref() else { continue };
                    match s.recv_from(&mut buf) {
                        Ok((n, endpoint)) => {
                            let (reply, seen, reflected) = core.handle(&buf[..n]);
                            if let Some(pkt) = reply {
                                let _ = s.send_to(&pkt, endpoint);
                            }
                            if seen || reflected {
                                if let Ok(mut st) = status_c.lock() {
                                    st.last_seen = Some(Instant::now());
                                    if reflected {
                                        st.reflected = st.reflected.wrapping_add(1);
                                    }
                                }
                            }
                        }
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                || e.kind() == std::io::ErrorKind::TimedOut =>
                        {
                            continue;
                        }
                        Err(e) => {
                            if stop_c.load(Ordering::Relaxed) {
                                break;
                            }
                            // iOS can revoke UDP sockets when backgrounded; drop and re-bind cleanly.
                            sock = None;
                            if let Ok(mut st) = status_c.lock() {
                                st.bound = false;
                                st.local_addr = None;
                                st.error = Some(format!("Socket đã ngắt ({e}), đang mở lại…"));
                            }
                            thread::sleep(Duration::from_millis(200));
                        }
                    }
                }

                drop(sock);
                if let Ok(mut st) = status_c.lock() {
                    st.bound = false;
                    st.local_addr = None;
                }
            })
            .ok();

        Self {
            stop,
            rebind_requested,
            bind_generation,
            status,
            thread: handle,
        }
    }

    pub fn wake_bind(&self) {
        self.rebind_requested.store(true, Ordering::Release);
    }

    pub fn bind_generation(&self) -> u64 {
        self.bind_generation.load(Ordering::Acquire)
    }

    pub fn wait_rebind(&self, max_wait: Duration) -> Value {
        let prev = self.bind_generation();
        self.wake_bind();
        let start = Instant::now();
        while start.elapsed() < max_wait {
            if self.bind_generation() > prev {
                let snap = self.snapshot();
                if snap["bound"].as_bool() == Some(true) {
                    return snap;
                }
            }
            thread::sleep(Duration::from_millis(15));
        }
        self.snapshot()
    }

    pub fn snapshot(&self) -> Value {
        let st = self.status.lock().ok();
        let (bound, addr, error, seen_secs, reflected) = match st {
            Some(s) => (
                s.bound,
                s.local_addr.map(|a| a.to_string()).unwrap_or_default(),
                s.error.clone().unwrap_or_default(),
                s.last_seen.map(|t| t.elapsed().as_secs_f64()),
                s.reflected,
            ),
            None => (false, String::new(), "Lock error".to_string(), None, 0),
        };
        json!({
            "ok": true,
            "running": true,
            "bound": bound,
            "addr": addr,
            "error": error,
            "last_seen_secs": seen_secs,
            "reflected": reflected,
            "config": LOOPBACK_CONF,
        })
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn global_slot() -> &'static Mutex<Option<ReflectorHandle>> {
    static SLOT: OnceLock<Mutex<Option<ReflectorHandle>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

pub fn start_default() -> Value {
    let mut guard = global_slot().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ref h) = *guard {
        return h.wait_rebind(Duration::from_millis(450));
    }
    let handle = ReflectorHandle::spawn(DEFAULT_ADDR);
    // Give the background thread a brief moment (up to 450ms) to bind `127.0.0.1:51820`
    // so the initial status returned to iOS / lockdown immediately reflects `bound: true`.
    for _ in 0..30 {
        let snap = handle.snapshot();
        if snap["bound"].as_bool() == Some(true) || !snap["error"].as_str().unwrap_or("").is_empty() {
            *guard = Some(handle);
            return snap;
        }
        thread::sleep(Duration::from_millis(15));
    }
    let snap = handle.snapshot();
    *guard = Some(handle);
    snap
}

/// Ensures the built-in `127.0.0.1:51820` reflector is running with a freshly rebound UDP socket
/// (required on iOS after background suspension revokes previously bound UDP sockets).
pub fn ensure_bound_fresh() -> Value {
    start_default()
}

pub fn stop_default() -> Value {
    let prev = {
        let mut guard = global_slot().lock().unwrap_or_else(|e| e.into_inner());
        guard.take()
    };
    if let Some(h) = prev {
        h.stop();
    }
    json!({"ok": true, "running": false, "bound": false})
}

pub fn status_default() -> Value {
    let guard = global_slot().lock().unwrap_or_else(|e| e.into_inner());
    match guard.as_ref() {
        Some(h) => h.snapshot(),
        None => json!({
            "ok": true,
            "running": false,
            "bound": false,
            "addr": "",
            "error": "",
            "last_seen_secs": Value::Null,
            "reflected": 0,
            "config": LOOPBACK_CONF,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn blake2s_rfc7693_vectors() {
        assert_eq!(
            hex(&blake2s_raw(&[], b"", 32)),
            "69217a3079908094e11121d042354a7c1f55b6482ca1a51e1b250dfd1ed0eef9"
        );
        assert_eq!(
            hex(&blake2s_raw(&[], b"abc", 32)),
            "508c5e8c327c14e2e1a72ba34eeb452f37458b209ed63a294d999b4c86675982"
        );
    }

    #[test]
    fn x25519_rfc7748_and_em_proxy_keys() {
        // RFC 7748 Section 5.2 test vector 1
        let s: [u8; 32] = unhex("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4")
            .try_into()
            .unwrap();
        let u: [u8; 32] = unhex("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c")
            .try_into()
            .unwrap();
        assert_eq!(
            hex(&x25519(&s, &u)),
            "c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552"
        );

        // em_proxy / SideStore.conf exact keypairs
        let srv_priv = decode_key32(SERVER_PRIVATE_B64);
        let srv_pub = x25519_basepoint(&srv_priv);
        assert_eq!(
            base64::engine::general_purpose::STANDARD.encode(srv_pub),
            "kHDoekeYhBvfW9a9UQ+UCmpbG423eejTjcjW+DT+JF0="
        );

        let cli_priv = decode_key32("AIIeeUDvk3NeAFJ9BWCQvPJize/9WZibMnGJ/0rt5k4=");
        let cli_pub = x25519_basepoint(&cli_priv);
        assert_eq!(
            base64::engine::general_purpose::STANDARD.encode(cli_pub),
            CLIENT_PUBLIC_B64
        );
        assert_eq!(x25519(&srv_priv, &cli_pub), x25519(&cli_priv, &srv_pub));
    }

    #[test]
    fn wireguard_handshake_and_ipv4_reflection_end_to_end() {
        let handle = ReflectorHandle::spawn("127.0.0.1:0");
        let mut bound_addr = None;
        for _ in 0..50 {
            let snap = handle.snapshot();
            if snap["bound"].as_bool() == Some(true) {
                bound_addr = snap["addr"].as_str().map(str::to_string);
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let addr = bound_addr.expect("reflector bound to ephemeral localhost port");

        let client_sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        client_sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        client_sock.connect(&addr).unwrap();

        // Simulate WireGuard client (Noise initiator) using SideStore.conf private key.
        let cli_priv = decode_key32("AIIeeUDvk3NeAFJ9BWCQvPJize/9WZibMnGJ/0rt5k4=");
        let srv_pub = decode_key32("kHDoekeYhBvfW9a9UQ+UCmpbG423eejTjcjW+DT+JF0=");
        let mut client = ReflectorCore::new(cli_priv, srv_pub);

        // 1. Client sends Type 1 Initiation -> Reflector replies Type 2 Response
        let init_msg = client.initiate().expect("client initiation");
        assert_eq!(init_msg.len(), 148);
        client_sock.send(&init_msg).unwrap();

        let mut resp_buf = [0u8; 256];
        let n = client_sock.recv(&mut resp_buf).unwrap();
        assert_eq!(n, 92);
        assert_eq!(resp_buf[0], MSG_RESPONSE);

        // 2. Client processes Type 2 -> receives keepalive & installs transport session
        let (keepalive, _, _) = client.handle(&resp_buf[..n]);
        let keepalive = keepalive.expect("client keepalive after response");
        client_sock.send(&keepalive).unwrap();

        // 3. Client sends an encrypted IPv4 packet (10.7.0.10 -> 10.7.0.1)
        let mut ipv4 = vec![0u8; 32];
        ipv4[0] = 0x45; // IPv4, IHL=5
        ipv4[2..4].copy_from_slice(&32u16.to_be_bytes());
        ipv4[12..16].copy_from_slice(&[10, 7, 0, 10]); // src
        ipv4[16..20].copy_from_slice(&[10, 7, 0, 1]);  // dst
        ipv4[20..24].copy_from_slice(b"PING");

        let sess = client.sessions.values_mut().next().expect("client session");
        let data_msg = sess.seal_packet(&ipv4).expect("sealed ipv4");
        client_sock.send(&data_msg).unwrap();

        // 4. Reflector sends back encrypted IPv4 with src/dst swapped (10.7.0.1 -> 10.7.0.10)
        let n = client_sock.recv(&mut resp_buf).unwrap();
        assert_eq!(resp_buf[0], MSG_DATA);
        let counter = u64::from_le_bytes(resp_buf[8..16].try_into().unwrap());
        let plain = aead_open(&sess.recv_key, counter, &resp_buf[16..n], &[]).expect("decrypt reflected");
        assert_eq!(&plain[12..16], &[10, 7, 0, 1]);
        assert_eq!(&plain[16..20], &[10, 7, 0, 10]);
        assert_eq!(&plain[20..24], b"PING");

        // 5. Unknown session index triggers reflector-initiated handshake recovery
        let mut stale = vec![MSG_DATA, 0, 0, 0, 0xDE, 0xAD, 0xBE, 0xEF];
        stale.extend_from_slice(&[0u8; 32]);
        client_sock.send(&stale).unwrap();
        let n = client_sock.recv(&mut resp_buf).unwrap();
        assert_eq!(n, 148);
        assert_eq!(resp_buf[0], MSG_INITIATION);

        let snap = handle.snapshot();
        assert_eq!(snap["reflected"].as_u64(), Some(1));
        handle.stop();
    }
}
