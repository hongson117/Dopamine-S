#import "DORenewManager.h"
#import "dopamine_renew.h"

#import <BackgroundTasks/BackgroundTasks.h>
#import <CommonCrypto/CommonDigest.h>
#import <Security/Security.h>
#import <UserNotifications/UserNotifications.h>
#import <arpa/inet.h>
#import <errno.h>
#import <fcntl.h>
#import <ifaddrs.h>
#import <netdb.h>
#import <net/if.h>
#import <netinet/in.h>
#import <poll.h>
#import <sys/socket.h>
#import <unistd.h>

#ifndef IPV6_BOUND_IF
#define IPV6_BOUND_IF 125
#endif

NSNotificationName const DORenewStatusDidChangeNotification = @"DORenewStatusDidChangeNotification";

static BOOL ds_is_roothide_bundle(void) {
    NSString *bid = [NSBundle mainBundle].bundleIdentifier.lowercaseString ?: @"";
    if ([bid containsString:@"roothide"]) return YES;
    NSString *marker = [[NSBundle mainBundle].bundlePath stringByAppendingPathComponent:@"Dopamine.roothide"];
    return [[NSFileManager defaultManager] fileExistsAtPath:marker];
}

static NSString *ds_keychain_service(void) {
    return ds_is_roothide_bundle()
        ? @"com.hongson117.dopamines-roothide.keychain"
        : @"com.hongson117.dopamines.keychain";
}
static NSString *const kDSKeychainPasswordKey   = @"apple_id_password";
static NSString *ds_app_refresh_task_id(void) {
    return ds_is_roothide_bundle()
        ? @"com.hongson117.dopamines-roothide.apprefresh"
        : @"com.hongson117.dopamines.apprefresh";
}
static NSString *ds_processing_task_id(void) {
    return ds_is_roothide_bundle()
        ? @"com.hongson117.dopamines-roothide.processing"
        : @"com.hongson117.dopamines.processing";
}
static NSString *ds_url_scheme(void) {
    return ds_is_roothide_bundle() ? @"dopamine-s-rh" : @"dopamine-s";
}
static NSString *ds_storage_folder_name(void) {
    return ds_is_roothide_bundle() ? @"Dopamine-S-Roothide" : @"Dopamine-S";
}
static NSString *const kDSWireGuardStoreURL     = @"https://apps.apple.com/app/id1441195209";
static NSString *const kDSWireGuardLoopbackConf =
    @"[Interface]\n"
    @"PrivateKey = AIIeeUDvk3NeAFJ9BWCQvPJize/9WZibMnGJ/0rt5k4=\n"
    @"Address = 10.7.0.10/24\n"
    @"\n"
    @"[Peer]\n"
    @"PublicKey = kHDoekeYhBvfW9a9UQ+UCmpbG423eejTjcjW+DT+JF0=\n"
    @"AllowedIPs = 10.7.0.1/32\n"
    @"Endpoint = 127.0.0.1:51820\n";

static NSString *const kPrefAutoRenewEnabled    = @"ds_daily_auto_renew_enabled";
static NSString *const kPrefAppleID             = @"ds_saved_apple_id";
static NSString *const kPrefLastRenewUnix       = @"ds_last_renew_unix";
static NSString *const kPrefLastRenewFast       = @"ds_last_renew_fast";
static NSString *const kPrefLastSuccessSummary  = @"ds_last_success_summary";
static NSString *const kPrefFastExpiresUnix     = @"ds_fast_renew_v2_expires_unix";
static NSString *const kPrefLegacyFastExpUnix   = @"ds_fast_renew_expires_unix";
static NSString *const kPrefPendingVPNRenew     = @"ds_pending_vpn_renew";
static NSString *const kPrefLastAutoVPNBounce   = @"ds_last_auto_vpn_bounce_unix";
static NSString *const kPrefLastUpdateCheckUnix = @"ds_last_github_update_check_unix";
static NSString *const kDSDefaultGitHubRepo     = @"hongson117/Dopamine-S";
static NSString *const kDSFallbackReleaseTag    = @"v3.0.13-s22";
static BOOL sDSAutoHotspotActivatedByApp = NO;

@implementation DORenewProfileStatus
@end

@implementation DOGitHubUpdateInfo
@end

@interface DORenewManager () <NSURLSessionDownloadDelegate>
@property (nonatomic, assign) BOOL isBusy;
@property (nonatomic, assign) BOOL isCheckingUpdate;
@property (nonatomic, strong, nullable) DOGitHubUpdateInfo *latestUpdateInfo;
@property (nonatomic, copy) NSString *progressStage;
@property (nonatomic, assign) double progressFraction;
@property (nonatomic, copy, nullable) NSString *lastError;
@property (nonatomic, copy, nullable) NSString *lastSuccessSummary;
@property (nonatomic, assign) int64_t lastRenewedUnix;
@property (nonatomic, assign) BOOL lastRenewWasFast;
@property (nonatomic, copy, nullable) NSString *activeOpID;
@property (nonatomic, strong) dispatch_queue_t workerQueue;
@property (nonatomic, strong, nullable) NSURLSessionDownloadTask *activeDownloadTask;
@property (nonatomic, copy, nullable) void (^downloadFinishedBlock)(NSURL * _Nullable tempFile, NSError * _Nullable err);
@property (nonatomic, strong, nullable) DOGitHubUpdateInfo *pendingVPNUpdateInfo;
@property (nonatomic, assign) BOOL wgReflectorBound;
@property (nonatomic, copy, nullable) NSString *wgReflectorError;
@end

static void ds_c_event_callback(void *ctx, const char *jsonEvent) {
    @autoreleasepool {
        if (!ctx || !jsonEvent) return;
        DORenewManager *mgr = (__bridge DORenewManager *)ctx;
        NSData *data = [NSData dataWithBytes:jsonEvent length:strlen(jsonEvent)];
        NSDictionary *dict = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        if (![dict isKindOfClass:[NSDictionary class]]) return;
        NSString *kind = [dict[@"kind"] isKindOfClass:[NSString class]] ? dict[@"kind"] : @"";
        if ([kind isEqualToString:@"diagnostic"]) {
            NSString *msg = [dict[@"message"] isKindOfClass:[NSString class]] ? dict[@"message"] : @"";
            if (msg.length > 0) {
                [mgr appendLog:[NSString stringWithFormat:@"[DIAG] %@", msg]];
            }
            return;
        }
        NSString *stage = [dict[@"stage"] isKindOfClass:[NSString class]] ? dict[@"stage"] : @"";
        double progress = [dict[@"progress"] isKindOfClass:[NSNumber class]] ? [dict[@"progress"] doubleValue] : -1.0;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (stage.length > 0) {
                mgr.progressStage = stage;
            }
            if (progress >= 0.0) {
                mgr.progressFraction = progress;
            }
            [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:mgr];
        });
    }
}

static int32_t ds_c_prompt_callback(void *ctx, const char *jsonQuestion, char *outBuf, size_t outCap) {
    @autoreleasepool {
        if (!ctx || !jsonQuestion || !outBuf || outCap == 0) return -1;
        DORenewManager *mgr = (__bridge DORenewManager *)ctx;
        NSData *data = [NSData dataWithBytes:jsonQuestion length:strlen(jsonQuestion)];
        NSDictionary *dict = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        if (![dict isKindOfClass:[NSDictionary class]]) return -1;

        NSString *kind = [dict[@"kind"] isKindOfClass:[NSString class]] ? dict[@"kind"] : @"";
        __block NSString *answer = nil;
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);

        dispatch_async(dispatch_get_main_queue(), ^{
            UIViewController *presenter = mgr.presenterViewController;
            if (!presenter) {
                for (UIScene *scene in [UIApplication sharedApplication].connectedScenes) {
                    if ([scene isKindOfClass:[UIWindowScene class]]) {
                        UIWindowScene *ws = (UIWindowScene *)scene;
                        for (UIWindow *w in ws.windows) {
                            if (w.isKeyWindow && w.rootViewController) {
                                presenter = w.rootViewController;
                                while (presenter.presentedViewController) {
                                    presenter = presenter.presentedViewController;
                                }
                                break;
                            }
                        }
                    }
                }
            }
            if (!presenter) {
                dispatch_semaphore_signal(sem);
                return;
            }

            if ([kind isEqualToString:@"2fa"]) {
                NSString *lastErr = [dict[@"last_error"] isKindOfClass:[NSString class]] ? dict[@"last_error"] : nil;
                NSString *msg = lastErr.length > 0
                    ? [NSString stringWithFormat:@"Mã trước không hợp lệ (%@). Nhập mã 6 số Apple ID:", lastErr]
                    : @"Nhập mã xác thực 2 bước (6 số) từ thiết bị tin cậy của bạn:";
                UIAlertController *ac = [UIAlertController alertControllerWithTitle:@"Xác thực 2 bước Apple ID"
                                                                            message:msg
                                                                     preferredStyle:UIAlertControllerStyleAlert];
                [ac addTextFieldWithConfigurationHandler:^(UITextField *tf) {
                    tf.placeholder = @"123456";
                    tf.keyboardType = UIKeyboardTypeNumberPad;
                }];
                [ac addAction:[UIAlertAction actionWithTitle:@"Gửi SMS" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a) {
                    answer = @"sms";
                    dispatch_semaphore_signal(sem);
                }]];
                [ac addAction:[UIAlertAction actionWithTitle:@"Hủy" style:UIAlertActionStyleCancel handler:^(UIAlertAction *a) {
                    answer = nil;
                    dispatch_semaphore_signal(sem);
                }]];
                [ac addAction:[UIAlertAction actionWithTitle:@"Xác nhận" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a) {
                    answer = ac.textFields.firstObject.text ?: @"";
                    dispatch_semaphore_signal(sem);
                }]];
                [presenter presentViewController:ac animated:YES completion:nil];
                return;
            }

            if ([kind isEqualToString:@"revoke_cert"]) {
                NSArray *certs = [dict[@"certs"] isKindOfClass:[NSArray class]] ? dict[@"certs"] : @[];
                UIAlertController *ac = [UIAlertController alertControllerWithTitle:@"Đạt giới hạn chứng chỉ Apple ID"
                                                                            message:@"Chọn 1 chứng chỉ cũ để thu hồi rồi tiếp tục gia hạn Dopamine-S:"
                                                                     preferredStyle:UIAlertControllerStyleActionSheet];
                for (NSDictionary *c in certs) {
                    if (![c isKindOfClass:[NSDictionary class]]) continue;
                    NSString *name = [c[@"name"] isKindOfClass:[NSString class]] ? c[@"name"] : @"Certificate";
                    NSString *serial = [c[@"serial"] isKindOfClass:[NSString class]] ? c[@"serial"] : @"";
                    if (serial.length == 0) continue;
                    NSString *title = [NSString stringWithFormat:@"Thu hồi: %@ (%@)", name, serial];
                    [ac addAction:[UIAlertAction actionWithTitle:title style:UIAlertActionStyleDestructive handler:^(UIAlertAction *a) {
                        answer = serial;
                        dispatch_semaphore_signal(sem);
                    }]];
                }
                [ac addAction:[UIAlertAction actionWithTitle:@"Hủy" style:UIAlertActionStyleCancel handler:^(UIAlertAction *a) {
                    answer = nil;
                    dispatch_semaphore_signal(sem);
                }]];
                if (ac.popoverPresentationController) {
                    ac.popoverPresentationController.sourceView = presenter.view;
                    ac.popoverPresentationController.sourceRect = CGRectMake(CGRectGetMidX(presenter.view.bounds), CGRectGetMidY(presenter.view.bounds), 1, 1);
                }
                [presenter presentViewController:ac animated:YES completion:nil];
                return;
            }

            dispatch_semaphore_signal(sem);
        });

        dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(180 * NSEC_PER_SEC)));
        if (answer == nil) return -1;
        const char *utf8 = answer.UTF8String;
        if (!utf8) return -1;
        strlcpy(outBuf, utf8, outCap);
        return 0;
    }
}

@implementation DORenewManager

+ (instancetype)sharedManager {
    static DORenewManager *shared = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        shared = [[DORenewManager alloc] init];
    });
    return shared;
}

- (instancetype)init {
    self = [super init];
    if (self) {
        _workerQueue = dispatch_queue_create("com.hongson117.dopamines.renew", DISPATCH_QUEUE_SERIAL);
        _progressStage = @"";
        NSUserDefaults *ud = [NSUserDefaults standardUserDefaults];
        if ([ud objectForKey:kPrefAutoRenewEnabled] == nil) {
            [ud setBool:YES forKey:kPrefAutoRenewEnabled];
        }
        _lastRenewedUnix = (int64_t)[ud doubleForKey:kPrefLastRenewUnix];
        _lastRenewWasFast = [ud boolForKey:kPrefLastRenewFast];
        _lastSuccessSummary = [ud stringForKey:kPrefLastSuccessSummary];
    }
    return self;
}

- (BOOL)isRootHideVariant {
    return ds_is_roothide_bundle();
}

- (NSString *)urlScheme {
    return ds_url_scheme();
}

- (NSString *)appDisplayTitle {
    return ds_is_roothide_bundle() ? @"Dopamine-RH" : @"Dopamine-S";
}

- (NSString *)currentReleaseTag {
    id raw = [[NSBundle mainBundle] objectForInfoDictionaryKey:@"DSReleaseTag"];
    if ([raw isKindOfClass:[NSString class]] && ((NSString *)raw).length > 0) {
        return (NSString *)raw;
    }
    return kDSFallbackReleaseTag;
}

- (NSString *)githubRepoSlug {
    id raw = [[NSBundle mainBundle] objectForInfoDictionaryKey:@"DSGitHubRepo"];
    if ([raw isKindOfClass:[NSString class]] && ((NSString *)raw).length > 0) {
        return (NSString *)raw;
    }
    return kDSDefaultGitHubRepo;
}

#pragma mark - Private Storage (Excluded From Backup + USB Staging Ingestion)

- (NSString *)privateStoragePath {
    NSArray<NSString *> *paths = NSSearchPathForDirectoriesInDomains(NSApplicationSupportDirectory, NSUserDomainMask, YES);
    NSString *base = paths.firstObject ?: NSTemporaryDirectory();
    NSString *dir = [[base stringByAppendingPathComponent:ds_storage_folder_name()] stringByAppendingPathComponent:@"Storage"];
    NSFileManager *fm = [NSFileManager defaultManager];
    if (![fm fileExistsAtPath:dir]) {
        [fm createDirectoryAtPath:dir withIntermediateDirectories:YES attributes:nil error:nil];
    }
    NSURL *url = [NSURL fileURLWithPath:dir isDirectory:YES];
    [url setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:nil];
    return dir;
}

- (NSString *)pairingFilePath {
    return [[self privateStoragePath] stringByAppendingPathComponent:@"pairing.plist"];
}

- (NSString *)logFilePath {
    NSString *base = [[self privateStoragePath] stringByDeletingLastPathComponent];
    return [base stringByAppendingPathComponent:@"renew.log"];
}

/// Atomically ingests pairing.plist, installation-identity.json, and owner signing keys staged by
/// the USB installer into Documents/Storage, then removes the staging copies from Documents so
/// sensitive credentials are never left on a file-sharing surface or backed up to iCloud/iTunes.
- (void)ingestUSBStagedFilesIfNeeded {
    NSArray<NSString *> *docPaths = NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, YES);
    NSString *docs = docPaths.firstObject;
    if (!docs) return;
    NSString *stagedDir = [docs stringByAppendingPathComponent:@"Storage"];
    NSFileManager *fm = [NSFileManager defaultManager];
    BOOL isDir = NO;
    if (![fm fileExistsAtPath:stagedDir isDirectory:&isDir] || !isDir) return;

    NSString *dstRoot = [self privateStoragePath];
    NSArray<NSString *> *items = [fm contentsOfDirectoryAtPath:stagedDir error:nil];
    if (items.count == 0) return;

    BOOL migratedAny = NO;
    for (NSString *name in items) {
        if ([name hasSuffix:@".tmp"]) continue;
        NSString *src = [stagedDir stringByAppendingPathComponent:name];
        NSString *dst = [dstRoot stringByAppendingPathComponent:name];
        BOOL itemIsDir = NO;
        [fm fileExistsAtPath:src isDirectory:&itemIsDir];
        if ([fm fileExistsAtPath:dst]) {
            [fm removeItemAtPath:dst error:nil];
        }
        NSError *moveErr = nil;
        if ([fm moveItemAtPath:src toPath:dst error:&moveErr]) {
            NSURL *dstURL = [NSURL fileURLWithPath:dst isDirectory:itemIsDir];
            [dstURL setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:nil];
            migratedAny = YES;
        }
    }

    if (migratedAny) {
        [self appendLog:@"Đã tiếp nhận file ghép nối & khóa ký từ bộ cài USB vào vùng bảo mật riêng."];
        NSString *idPath = [dstRoot stringByAppendingPathComponent:@"installation-identity.json"];
        NSData *idData = [NSData dataWithContentsOfFile:idPath];
        if (idData) {
            NSDictionary *idDict = [NSJSONSerialization JSONObjectWithData:idData options:0 error:nil];
            NSString *email = [idDict[@"apple_id"] isKindOfClass:[NSString class]] ? idDict[@"apple_id"] : nil;
            if (email.length > 0 && self.savedAppleID.length == 0) {
                self.savedAppleID = email;
            }
        }
        NSArray<NSString *> *remaining = [fm contentsOfDirectoryAtPath:stagedDir error:nil];
        if (remaining.count == 0) {
            [fm removeItemAtPath:stagedDir error:nil];
        }
    }
}

#pragma mark - Lifecycle, Background Tasks & URL Scheme

- (void)postStatusDidChangeOnMainThread {
    if ([NSThread isMainThread]) {
        [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{
            [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
        });
    }
}

- (void)cleanupStaleTempArtifacts {
    dispatch_async(self.workerQueue, ^{
        NSFileManager *fm = [NSFileManager defaultManager];
        NSString *tmpDir = NSTemporaryDirectory();
        NSArray<NSString *> *items = [fm contentsOfDirectoryAtPath:tmpDir error:nil];
        NSDate *cutoff = [NSDate dateWithTimeIntervalSinceNow:-3600.0];
        NSUInteger removed = 0;
        for (NSString *name in items) {
            if (!([name hasPrefix:@"dopamine-s-renew-"] || [name hasPrefix:@"gh-update-"] || [name hasPrefix:@"dl-hold-"])) {
                continue;
            }
            NSString *full = [tmpDir stringByAppendingPathComponent:name];
            NSDictionary *attrs = [fm attributesOfItemAtPath:full error:nil];
            NSDate *mtime = attrs[NSFileModificationDate];
            if (!mtime || [mtime compare:cutoff] == NSOrderedAscending) {
                if ([fm removeItemAtPath:full error:nil]) {
                    removed++;
                }
            }
        }
        if (removed > 0) {
            [self appendLog:[NSString stringWithFormat:@"[CLEANUP] Đã dọn %lu tệp tạm IPA cũ trong /tmp.", (unsigned long)removed]];
        }
    });
}

- (void)reconcileEmbeddedProfileOnLaunch {
    NSUserDefaults *ud = [NSUserDefaults standardUserDefaults];
    // Discard unverified pre-s17 misagent expiry cache so an expiring embedded profile is never masked.
    if ([ud objectForKey:kPrefLegacyFastExpUnix] != nil) {
        [ud removeObjectForKey:kPrefLegacyFastExpUnix];
    }
    DORenewProfileStatus *st = [self currentProfileStatus];
    if (st.isTrollStore || st.embeddedExpiresUnix <= 0) return;
    int64_t inferredCreated = st.embeddedExpiresUnix - (7 * 86400);
    if (inferredCreated > self.lastRenewedUnix + 60) {
        self.lastRenewedUnix = inferredCreated;
        self.lastRenewWasFast = NO;
        self.lastSuccessSummary = [NSString stringWithFormat:@"Đã ký lại đầy đủ %@ (embedded.mobileprovision mới 7 ngày).", self.appDisplayTitle];
        [ud setDouble:(double)inferredCreated forKey:kPrefLastRenewUnix];
        [ud setBool:NO forKey:kPrefLastRenewFast];
        [ud setObject:self.lastSuccessSummary forKey:kPrefLastSuccessSummary];
        [ud setDouble:(double)st.embeddedExpiresUnix forKey:kPrefFastExpiresUnix];
        [self appendLog:[NSString stringWithFormat:@"[OK] Xác nhận embedded.mobileprovision mới (còn %.2f ngày).", st.embeddedRemainingDays]];
    }
}

- (void)applicationDidFinishLaunching {
    ds_init();
    [self ensureWireGuardReflector];
    [self ingestUSBStagedFilesIfNeeded];
    [self reconcileEmbeddedProfileOnLaunch];
    [self cleanupStaleTempArtifacts];
    [self registerBackgroundTasks];
    [self scheduleNextBackgroundCheck];
    [[UNUserNotificationCenter currentNotificationCenter]
        requestAuthorizationWithOptions:(UNAuthorizationOptionAlert | UNAuthorizationOptionSound)
                      completionHandler:^(BOOL granted, NSError * _Nullable error) {}];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(2.0 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        [self checkGitHubUpdateForce:NO completion:nil];
    });
}

- (BOOL)isAutoRenewDueForStatus:(DORenewProfileStatus *)st reason:(NSString * _Nullable * _Nullable)outReason {
    if (!st || st.isTrollStore || !st.hasProfile) return NO;
    // CRITICAL (iOS 15-16): Never allow embedded.mobileprovision inside .app to expire even if misagent ran.
    if (st.embeddedExpiresUnix > 0 && st.embeddedRemainingDays <= 3.0) {
        if (outReason) *outReason = [NSString stringWithFormat:@"embedded.mobileprovision còn %.2f ngày (≤ 3 ngày) — cần ký lại đầy đủ", st.embeddedRemainingDays];
        return YES;
    }
    int64_t now = (int64_t)[[NSDate date] timeIntervalSince1970];
    // Infer initial install time from (expiresUnix - 7 days) if lastRenewedUnix has not been recorded yet.
    int64_t effectiveLast = self.lastRenewedUnix;
    if (effectiveLast <= 0 && st.expiresUnix > (7 * 86400)) {
        effectiveLast = st.expiresUnix - (7 * 86400);
    }
    if (effectiveLast > 0) {
        NSDate *lastDate = [NSDate dateWithTimeIntervalSince1970:(NSTimeInterval)effectiveLast];
        BOOL isNewCalendarDay = ![[NSCalendar currentCalendar] isDateInToday:lastDate];
        if (isNewCalendarDay && st.remainingDays < 6.85) {
            if (outReason) *outReason = [NSString stringWithFormat:@"đã sang ngày mới (còn %.2f ngày · embedded %.2fd)", st.remainingDays, st.embeddedRemainingDays];
            return YES;
        }
        if ((now - effectiveLast) >= 86400) {
            if (outReason) *outReason = [NSString stringWithFormat:@"quá 24h (%.1fh, còn %.2f ngày · embedded %.2fd)", (double)(now - effectiveLast) / 3600.0, st.remainingDays, st.embeddedRemainingDays];
            return YES;
        }
    }
    if (st.remainingDays < 5.8) {
        if (outReason) *outReason = [NSString stringWithFormat:@"còn dưới 5.8 ngày (%.2f ngày)", st.remainingDays];
        return YES;
    }
    return NO;
}

- (void)applicationDidBecomeActive {
    [self ensureWireGuardReflector];
    [self ingestUSBStagedFilesIfNeeded];

    if (self.pendingVPNUpdateInfo && [self isLoopbackVPNActive] && !self.isBusy) {
        DOGitHubUpdateInfo *upd = self.pendingVPNUpdateInfo;
        self.pendingVPNUpdateInfo = nil;
        [self appendLog:[NSString stringWithFormat:@"LocalDevVPN đã bật — tiếp tục nâng cấp lên %@.", upd.latestTag]];
        [self installGitHubUpdate:upd completion:nil];
        return;
    }

    NSUserDefaults *ud = [NSUserDefaults standardUserDefaults];
    if ([ud boolForKey:kPrefPendingVPNRenew]) {
        [ud setBool:NO forKey:kPrefPendingVPNRenew];
        if ([self isLoopbackVPNActive]) {
            [self appendLog:@"LocalDevVPN đã bật — bắt đầu gia hạn tự động."];
            [self renewNowInteractive:YES forceFullReinstall:NO completion:nil];
            return;
        } else {
            [self appendLog:@"[AUTO-FG] Quay lại từ LocalDevVPN nhưng VPN 10.7.0.1 vẫn chưa bật."];
        }
    }

    if (!self.dailyAutoRenewEnabled || self.isBusy) return;
    DORenewProfileStatus *st = [self currentProfileStatus];
    if (st.isTrollStore) return;
    if (!self.hasPairingFile || self.savedAppleID.length == 0 || !self.hasSavedPassword) return;

    NSString *dueReason = nil;
    if (![self isAutoRenewDueForStatus:st reason:&dueReason]) return;

    if ([self isLoopbackVPNActive]) {
        [self appendLog:[NSString stringWithFormat:@"[AUTO-FG] Đến hạn (%@) + VPN 10.7.0.1 sẵn sàng → tự gia hạn.", dueReason ?: @"hàng ngày"]];
        [self renewNowInteractive:NO forceFullReinstall:NO completion:nil];
    } else if ([self isLocalDevVPNInstalled]) {
        // Automatically bounce through LocalDevVPN once per 4 hours so a new day auto-renews cleanly.
        int64_t now = (int64_t)[[NSDate date] timeIntervalSince1970];
        int64_t lastBounce = (int64_t)[ud doubleForKey:kPrefLastAutoVPNBounce];
        if ((now - lastBounce) >= (4 * 3600)) {
            [ud setDouble:(double)now forKey:kPrefLastAutoVPNBounce];
            [self appendLog:[NSString stringWithFormat:@"[AUTO-FG] Đến hạn (%@) nhưng VPN 10.7.0.1 đang tắt → tự bật LocalDevVPN để gia hạn.", dueReason ?: @"hàng ngày"]];
            [self openLocalDevVPNOrStoreAndPendingRenew:YES];
        } else {
            [self appendLog:[NSString stringWithFormat:@"[AUTO-FG] Đến hạn (%@) nhưng VPN 10.7.0.1 đang tắt (đã thử mở VPN gần đây, chờ bật thủ công).", dueReason ?: @"hàng ngày"]];
        }
    } else if ([self isWireGuardInstalled]) {
        [self appendLog:[NSString stringWithFormat:@"[AUTO-FG] Đến hạn (%@) nhưng VPN 10.7.0.1 đang tắt — hãy bật WireGuard rồi mở lại app.", dueReason ?: @"hàng ngày"]];
    } else {
        [self appendLog:[NSString stringWithFormat:@"[AUTO-FG] Đến hạn (%@) nhưng chưa cài LocalDevVPN hoặc WireGuard.", dueReason ?: @"hàng ngày"]];
    }
}

- (BOOL)handleIncomingURL:(NSURL *)url {
    if (!url) return NO;
    if (![url.scheme.lowercaseString isEqualToString:ds_url_scheme()]) return NO;
    NSString *host = url.host.lowercaseString ?: @"";
    if ([host isEqualToString:@"done"]) {
        return YES;
    }
    if ([host isEqualToString:@"hotspot-setup"]) {
        sDSAutoHotspotActivatedByApp = NO;
        [[NSUserDefaults standardUserDefaults] setBool:NO forKey:kPrefPendingVPNRenew];
        dispatch_async(dispatch_get_main_queue(), ^{
            self.lastError = @"Chưa có phím tắt 'AutoHotspot' (2 dòng: Nếu Đầu vào phím tắt là off → Tắt Hotspot; Ngược lại → Bật Hotspot). Tạo 1 lần trong Phím tắt để tự động hoàn toàn trên 4G/5G.";
            [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
        });
        return YES;
    }
    if ([host isEqualToString:@"resume"]) {
        [self ingestUSBStagedFilesIfNeeded];
        [self appendLog:[NSString stringWithFormat:@"Nhận callback %@://resume từ AutoHotspot → tiếp tục gia hạn.", ds_url_scheme()]];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(1.2 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
            [self renewNowInteractive:NO forceFullReinstall:NO completion:^(BOOL ok, NSString *msg) {
                if (sDSAutoHotspotActivatedByApp) {
                    sDSAutoHotspotActivatedByApp = NO;
                    NSURLComponents *c = [NSURLComponents componentsWithString:@"shortcuts://x-callback-url/run-shortcut"];
                    c.queryItems = @[
                        [NSURLQueryItem queryItemWithName:@"name" value:@"AutoHotspot"],
                        [NSURLQueryItem queryItemWithName:@"input" value:@"text"],
                        [NSURLQueryItem queryItemWithName:@"text" value:@"off"],
                        [NSURLQueryItem queryItemWithName:@"x-success" value:[NSString stringWithFormat:@"%@://done", ds_url_scheme()]],
                    ];
                    if (c.URL) {
                        dispatch_async(dispatch_get_main_queue(), ^{
                            [[UIApplication sharedApplication] openURL:c.URL options:@{} completionHandler:nil];
                        });
                    }
                }
                [self postLocalNotificationWithTitle:ok
                                               ? [NSString stringWithFormat:@"%@ đã gia hạn 7 ngày", self.appDisplayTitle]
                                               : [NSString stringWithFormat:@"%@ chưa gia hạn được", self.appDisplayTitle]
                                                body:msg];
            }];
        });
        return YES;
    }
    if ([host isEqualToString:@"refresh"] || [host isEqualToString:@"renew"]) {
        [self ingestUSBStagedFilesIfNeeded];
        [self appendLog:[NSString stringWithFormat:@"Nhận lệnh tự động hóa %@://refresh.", ds_url_scheme()]];
        if (![self isLoopbackVPNActive]) {
            [self openLocalDevVPNOrStoreAndPendingRenew:YES];
            return YES;
        }
        [self renewNowInteractive:NO forceFullReinstall:NO completion:^(BOOL ok, NSString *msg) {
            [self postLocalNotificationWithTitle:ok
                                           ? [NSString stringWithFormat:@"%@ đã gia hạn 7 ngày", self.appDisplayTitle]
                                           : [NSString stringWithFormat:@"%@ chưa gia hạn được", self.appDisplayTitle]
                                            body:msg];
        }];
        return YES;
    }
    return YES;
}

- (void)registerBackgroundTasks {
    BGTaskScheduler *scheduler = [BGTaskScheduler sharedScheduler];
    __weak typeof(self) weakSelf = self;
    [scheduler registerForTaskWithIdentifier:ds_app_refresh_task_id()
                                  usingQueue:nil
                               launchHandler:^(__kindof BGTask * _Nonnull task) {
        [weakSelf handleBackgroundTask:task budgetSeconds:24];
    }];
    [scheduler registerForTaskWithIdentifier:ds_processing_task_id()
                                  usingQueue:nil
                               launchHandler:^(__kindof BGTask * _Nonnull task) {
        [weakSelf handleBackgroundTask:task budgetSeconds:90];
    }];
}

- (void)scheduleNextBackgroundCheck {
    if (!self.dailyAutoRenewEnabled) return;
    BGAppRefreshTaskRequest *req = [[BGAppRefreshTaskRequest alloc] initWithIdentifier:ds_app_refresh_task_id()];
    req.earliestBeginDate = [NSDate dateWithTimeIntervalSinceNow:4 * 3600];
    NSError *err = nil;
    [[BGTaskScheduler sharedScheduler] submitTaskRequest:req error:&err];

    BGProcessingTaskRequest *proc = [[BGProcessingTaskRequest alloc] initWithIdentifier:ds_processing_task_id()];
    proc.requiresNetworkConnectivity = YES;
    proc.requiresExternalPower = NO;
    proc.earliestBeginDate = [NSDate dateWithTimeIntervalSinceNow:4 * 3600];
    NSError *procErr = nil;
    [[BGTaskScheduler sharedScheduler] submitTaskRequest:proc error:&procErr];
}

- (void)scheduleUrgentProcessingCheck {
    if (!self.dailyAutoRenewEnabled) return;
    BGProcessingTaskRequest *proc = [[BGProcessingTaskRequest alloc] initWithIdentifier:ds_processing_task_id()];
    proc.requiresNetworkConnectivity = YES;
    proc.requiresExternalPower = NO;
    proc.earliestBeginDate = [NSDate dateWithTimeIntervalSinceNow:60];
    NSError *procErr = nil;
    [[BGTaskScheduler sharedScheduler] submitTaskRequest:proc error:&procErr];
}

- (void)handleBackgroundTask:(BGTask *)task budgetSeconds:(int)budgetSeconds {
    [self scheduleNextBackgroundCheck];
    [self ingestUSBStagedFilesIfNeeded];
    // Rebind the built-in 127.0.0.1:51820 UDP WireGuard reflector synchronously on background wake
    // so iOS-revoked sockets from prior suspension never cause immediate TCP failures on 10.7.0.1.
    NSDictionary *wgRes = [self invokeCoreOp:@"wg_loopback_start" payload:@{} interactive:NO];
    BOOL wgBound = [wgRes[@"bound"] boolValue];
    NSString *wgErr = [wgRes[@"error"] isKindOfClass:[NSString class]] ? wgRes[@"error"] : @"";
    dispatch_async(dispatch_get_main_queue(), ^{
        self.wgReflectorBound = wgBound;
        self.wgReflectorError = wgErr;
        [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
    });

    DORenewProfileStatus *st = [self currentProfileStatus];
    if (st.isTrollStore || !self.dailyAutoRenewEnabled) {
        [task setTaskCompletedWithSuccess:YES];
        return;
    }

    NSString *dueReason = nil;
    BOOL due = [self isAutoRenewDueForStatus:st reason:&dueReason];
    BOOL hasCreds = (self.hasPairingFile && self.savedAppleID.length > 0 && self.hasSavedPassword);
    BOOL vpnUp = [self isLoopbackVPNActive];
    [self appendLog:[NSString stringWithFormat:@"[AUTO-BG] Tỉnh dậy (%@): due=%d (%@) vpn=%d wg=%d creds=%d rem=%.2fd emb=%.2fd",
                     task.identifier ?: @"bg", due ? 1 : 0, dueReason ?: @"chưa đến hạn", vpnUp ? 1 : 0, wgBound ? 1 : 0, hasCreds ? 1 : 0, st.remainingDays, st.embeddedRemainingDays]];
    if (!due) {
        [task setTaskCompletedWithSuccess:YES];
        return;
    }

    if (!hasCreds) {
        if (st.hasProfile && st.remainingDays <= 3.0) {
            [self postLocalNotificationWithTitle:[NSString stringWithFormat:@"%@ sắp hết hạn chứng chỉ", self.appDisplayTitle]
                                            body:[NSString stringWithFormat:@"Còn %.1f ngày. Mở %@ để đăng nhập Apple ID và gia hạn.", st.remainingDays, self.appDisplayTitle]];
        }
        [task setTaskCompletedWithSuccess:YES];
        return;
    }

    if (!vpnUp) {
        if (st.hasProfile && st.remainingDays <= 4.0) {
            [self postLocalNotificationWithTitle:[NSString stringWithFormat:@"Cần bật VPN 10.7.0.1 để gia hạn %@", self.appDisplayTitle]
                                            body:[NSString stringWithFormat:@"%@ còn %.1f ngày. Bật WireGuard (Loopback.conf) hoặc LocalDevVPN rồi mở %@ để gia hạn 7 ngày.", self.appDisplayTitle, st.remainingDays, self.appDisplayTitle]];
        }
        [task setTaskCompletedWithSuccess:YES];
        return;
    }

    __weak typeof(self) weakSelf = self;
    task.expirationHandler = ^{
        [weakSelf appendLog:@"[AUTO-BG] Hết thời gian chạy nền của iOS — hủy tác vụ an toàn."];
        [weakSelf cancelCurrentOperation];
    };

    [self runRenewWithInteractive:NO forceFull:NO overrideIPAPath:nil budgetSeconds:budgetSeconds completion:^(BOOL ok, NSString *msg) {
        [weakSelf postLocalNotificationWithTitle:ok
                                       ? [NSString stringWithFormat:@"%@ đã tự gia hạn nền (7 ngày)", weakSelf.appDisplayTitle]
                                       : [NSString stringWithFormat:@"%@ cần bạn mở để gia hạn", weakSelf.appDisplayTitle]
                                            body:msg];
        [task setTaskCompletedWithSuccess:ok];
    }];
}

- (void)postLocalNotificationWithTitle:(NSString *)title body:(NSString *)body {
    UNMutableNotificationContent *content = [[UNMutableNotificationContent alloc] init];
    content.title = title;
    content.body = body;
    content.sound = [UNNotificationSound defaultSound];
    UNNotificationRequest *req = [UNNotificationRequest requestWithIdentifier:NSUUID.UUID.UUIDString
                                                                      content:content
                                                                      trigger:nil];
    [[UNUserNotificationCenter currentNotificationCenter] addNotificationRequest:req withCompletionHandler:nil];
}

#pragma mark - Preferences & Independent Keychain

- (BOOL)dailyAutoRenewEnabled {
    return [[NSUserDefaults standardUserDefaults] boolForKey:kPrefAutoRenewEnabled];
}

- (void)setDailyAutoRenewEnabled:(BOOL)enabled {
    [[NSUserDefaults standardUserDefaults] setBool:enabled forKey:kPrefAutoRenewEnabled];
    if (enabled) {
        [self scheduleNextBackgroundCheck];
    }
    [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
}

- (nullable NSString *)savedAppleID {
    return [[NSUserDefaults standardUserDefaults] stringForKey:kPrefAppleID];
}

- (void)setSavedAppleID:(nullable NSString *)appleID {
    if (appleID.length > 0) {
        [[NSUserDefaults standardUserDefaults] setObject:appleID forKey:kPrefAppleID];
    } else {
        [[NSUserDefaults standardUserDefaults] removeObjectForKey:kPrefAppleID];
    }
}

- (nullable NSString *)readKeychainPassword {
    NSDictionary *query = @{
        (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService: ds_keychain_service(),
        (__bridge id)kSecAttrAccount: kDSKeychainPasswordKey,
        (__bridge id)kSecReturnData: @YES,
        (__bridge id)kSecMatchLimit: (__bridge id)kSecMatchLimitOne,
    };
    CFTypeRef result = NULL;
    OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &result);
    if (status != errSecSuccess || !result) return nil;
    NSData *data = (__bridge_transfer NSData *)result;
    return [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
}

- (BOOL)hasSavedPassword {
    return [self readKeychainPassword].length > 0;
}

- (void)saveAppleID:(NSString *)appleID password:(NSString *)password {
    self.savedAppleID = [appleID stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
    NSDictionary *delQuery = @{
        (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService: ds_keychain_service(),
        (__bridge id)kSecAttrAccount: kDSKeychainPasswordKey,
    };
    SecItemDelete((__bridge CFDictionaryRef)delQuery);
    if (password.length > 0) {
        NSData *pwData = [password dataUsingEncoding:NSUTF8StringEncoding];
        NSDictionary *addQuery = @{
            (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService: ds_keychain_service(),
            (__bridge id)kSecAttrAccount: kDSKeychainPasswordKey,
            (__bridge id)kSecAttrAccessible: (__bridge id)kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            (__bridge id)kSecValueData: pwData,
        };
        SecItemAdd((__bridge CFDictionaryRef)addQuery, NULL);
    }
    [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
}

- (void)clearSavedCredentials {
    self.savedAppleID = nil;
    NSDictionary *delQuery = @{
        (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService: ds_keychain_service(),
        (__bridge id)kSecAttrAccount: kDSKeychainPasswordKey,
    };
    SecItemDelete((__bridge CFDictionaryRef)delQuery);
    [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
}

- (BOOL)hasPairingFile {
    [self ingestUSBStagedFilesIfNeeded];
    return [[NSFileManager defaultManager] fileExistsAtPath:[self pairingFilePath]];
}

- (NSString *)pairingModeLabel {
    if (!self.hasPairingFile) return @"Chưa có file ghép nối (nhập từ Tệp hoặc chạy --pair-only)";
    NSDictionary *plist = [NSDictionary dictionaryWithContentsOfFile:[self pairingFilePath]];
    if (plist[@"HostCertificate"] && plist[@"DeviceCertificate"]) {
        return @"Classic Lockdown (iOS 15–16 · 10.7.0.1:62078)";
    }
    return @"RemotePairing TLS-PSK (iOS 17–26 · 10.7.0.1)";
}

- (BOOL)importPairingFileFromURL:(NSURL *)url errorMessage:(NSString * _Nullable * _Nullable)outError {
    if (!url) {
        if (outError) *outError = @"Chưa chọn file ghép nối.";
        return NO;
    }
    BOOL accessed = [url startAccessingSecurityScopedResource];
    NSError *readErr = nil;
    NSData *data = [NSData dataWithContentsOfURL:url options:0 error:&readErr];
    if (accessed) {
        [url stopAccessingSecurityScopedResource];
    }
    if (!data || data.length == 0) {
        if (outError) *outError = readErr.localizedDescription ?: @"Không đọc được nội dung file ghép nối.";
        return NO;
    }

    NSString *tmpPath = [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"ds-import-%@.plist", NSUUID.UUID.UUIDString]];
    if (![data writeToFile:tmpPath atomically:YES]) {
        if (outError) *outError = @"Không ghi được file tạm để kiểm tra ghép nối.";
        return NO;
    }

    NSDictionary *valRes = [self invokeCoreOp:@"validate_pairing"
                                      payload:@{@"pairing_path": tmpPath}
                                  interactive:NO];
    NSFileManager *fm = [NSFileManager defaultManager];
    if (![valRes[@"ok"] boolValue]) {
        [fm removeItemAtPath:tmpPath error:nil];
        NSString *errMsg = [valRes[@"error"] isKindOfClass:[NSString class]] ? valRes[@"error"] : @"File ghép nối không hợp lệ.";
        if (outError) *outError = errMsg;
        return NO;
    }

    NSString *dst = [self pairingFilePath];
    [fm removeItemAtPath:dst error:nil];
    NSError *moveErr = nil;
    BOOL moved = [fm moveItemAtPath:tmpPath toPath:dst error:&moveErr];
    if (!moved) {
        [fm removeItemAtPath:tmpPath error:nil];
        if (outError) *outError = moveErr.localizedDescription ?: @"Không lưu được file ghép nối vào vùng bảo mật riêng.";
        return NO;
    }
    NSURL *dstURL = [NSURL fileURLWithPath:dst];
    [dstURL setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:nil];

    NSString *mode = [valRes[@"mode"] isKindOfClass:[NSString class]] ? valRes[@"mode"] : @"Lockdown/RemotePairing";
    [self appendLog:[NSString stringWithFormat:@"Đã nhập file ghép nối trực tiếp trên máy (%@).", mode]];
    [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
    return YES;
}

#pragma mark - Loopback VPN (LocalDevVPN / WireGuard)

/// Fast 60ms non-blocking TCP probe to 10.7.0.1:62078 used only when a non-10.7.x utun
/// is active. Local loopback either connects (iOS 15-16 lockdownd) or returns immediate ECONNREFUSED (iOS 17-26).
static BOOL ds_probe_tcp_loopback_fast(void) {
    static NSTimeInterval sLastProbeTime = 0;
    static BOOL sLastProbeResult = NO;
    NSTimeInterval now = [[NSDate date] timeIntervalSince1970];
    if ((now - sLastProbeTime) < 2.0) {
        return sLastProbeResult;
    }

    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) return NO;
    int flags = fcntl(fd, F_GETFL, 0);
    if (flags >= 0) {
        fcntl(fd, F_SETFL, flags | O_NONBLOCK);
    }

    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_port = htons(62078);
    inet_pton(AF_INET, "10.7.0.1", &addr.sin_addr);

    BOOL ok = NO;
    int rc = connect(fd, (struct sockaddr *)&addr, sizeof(addr));
    if (rc == 0) {
        ok = YES;
    } else if (errno == ECONNREFUSED) {
        ok = YES;
    } else if (errno == EINPROGRESS) {
        struct pollfd pfd;
        pfd.fd = fd;
        pfd.events = POLLOUT;
        pfd.revents = 0;
        int prc = poll(&pfd, 1, 60);
        if (prc > 0) {
            int so_err = 0;
            socklen_t slen = sizeof(so_err);
            if (getsockopt(fd, SOL_SOCKET, SO_ERROR, &so_err, &slen) == 0) {
                if (so_err == 0 || so_err == ECONNREFUSED) {
                    ok = YES;
                }
            }
        }
    }
    close(fd);
    sLastProbeTime = now;
    sLastProbeResult = ok;
    return ok;
}

/// Clean-room zero-VPN local loopback probe (`AF_INET6` + `IPV6_V6ONLY = 0` + `IPV6_BOUND_IF = lo0`)
/// using a locally deliverable non-loopback, non-P2P IPv4 interface (`en0` Wi-Fi or `bridge100` Personal Hotspot).
static BOOL ds_probe_direct_lo0_pair(const char * _Nullable srcIPv4, const char *dstIPv4, int timeoutMs) {
    unsigned int lo0 = if_nametoindex("lo0");
    if (lo0 == 0) return NO;
    int fd = socket(AF_INET6, SOCK_STREAM, 0);
    if (fd < 0) return NO;

    int one = 1;
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof(one));
    int zero = 0;
    if (setsockopt(fd, IPPROTO_IPV6, IPV6_V6ONLY, &zero, sizeof(zero)) != 0 ||
        setsockopt(fd, IPPROTO_IPV6, IPV6_BOUND_IF, &lo0, sizeof(lo0)) != 0) {
        close(fd);
        return NO;
    }

    if (srcIPv4 && srcIPv4[0] != '\0') {
        char mappedSrc[64] = {0};
        snprintf(mappedSrc, sizeof(mappedSrc), "::ffff:%s", srcIPv4);
        struct sockaddr_in6 src;
        memset(&src, 0, sizeof(src));
        src.sin6_len = sizeof(src);
        src.sin6_family = AF_INET6;
        if (inet_pton(AF_INET6, mappedSrc, &src.sin6_addr) != 1 ||
            bind(fd, (struct sockaddr *)&src, sizeof(src)) != 0) {
            close(fd);
            return NO;
        }
    }

    int flags = fcntl(fd, F_GETFL, 0);
    if (flags >= 0) fcntl(fd, F_SETFL, flags | O_NONBLOCK);

    char mappedDst[64] = {0};
    snprintf(mappedDst, sizeof(mappedDst), "::ffff:%s", dstIPv4);
    struct sockaddr_in6 dst;
    memset(&dst, 0, sizeof(dst));
    dst.sin6_len = sizeof(dst);
    dst.sin6_family = AF_INET6;
    dst.sin6_port = htons(62078);
    if (inet_pton(AF_INET6, mappedDst, &dst.sin6_addr) != 1) {
        close(fd);
        return NO;
    }

    BOOL ok = NO;
    int rc = connect(fd, (struct sockaddr *)&dst, sizeof(dst));
    if (rc == 0 || errno == ECONNREFUSED) {
        ok = YES;
    } else if (errno == EINPROGRESS) {
        struct pollfd pfd;
        pfd.fd = fd;
        pfd.events = POLLOUT;
        pfd.revents = 0;
        if (poll(&pfd, 1, timeoutMs) > 0) {
            int so_err = 0;
            socklen_t slen = sizeof(so_err);
            if (getsockopt(fd, SOL_SOCKET, SO_ERROR, &so_err, &slen) == 0 &&
                (so_err == 0 || so_err == ECONNREFUSED)) {
                ok = YES;
            }
        }
    }
    close(fd);
    return ok;
}

static BOOL ds_probe_direct_local_lockdown(void) {
    static NSTimeInterval sLastDirectTime = 0;
    static BOOL sLastDirectOK = NO;
    NSTimeInterval now = [[NSDate date] timeIntervalSince1970];
    if ((now - sLastDirectTime) < 2.0) {
        return sLastDirectOK;
    }

    struct ifaddrs *head = NULL;
    if (getifaddrs(&head) != 0 || !head) {
        sLastDirectTime = now;
        sLastDirectOK = NO;
        return NO;
    }

    BOOL ok = NO;
    for (struct ifaddrs *cur = head; cur != NULL && !ok; cur = cur->ifa_next) {
        if (!cur->ifa_name || !cur->ifa_addr || cur->ifa_addr->sa_family != AF_INET) continue;
        unsigned int fl = cur->ifa_flags;
        if ((fl & IFF_UP) == 0) continue;
        if ((fl & (IFF_LOOPBACK | IFF_POINTOPOINT)) != 0) continue;
        if (strncmp(cur->ifa_name, "lo", 2) == 0 ||
            strncmp(cur->ifa_name, "pdp", 3) == 0 ||
            strncmp(cur->ifa_name, "utun", 4) == 0 ||
            strncmp(cur->ifa_name, "ipsec", 5) == 0 ||
            strncmp(cur->ifa_name, "awdl", 4) == 0 ||
            strncmp(cur->ifa_name, "llw", 3) == 0) {
            continue;
        }
        char ip[NI_MAXHOST] = {0};
        if (getnameinfo(cur->ifa_addr, cur->ifa_addr->sa_len, ip, sizeof(ip), NULL, 0, NI_NUMERICHOST) != 0) continue;
        if (ip[0] == '\0' || strcmp(ip, "0.0.0.0") == 0 || strncmp(ip, "127.", 4) == 0 || strncmp(ip, "169.254.", 8) == 0) continue;
        if (ds_probe_direct_lo0_pair(NULL, ip, 120) ||
            ds_probe_direct_lo0_pair(ip, "0.0.0.0", 120) ||
            ds_probe_direct_lo0_pair(ip, ip, 120)) {
            ok = YES;
        }
    }
    freeifaddrs(head);
    sLastDirectTime = now;
    sLastDirectOK = ok;
    return ok;
}

- (BOOL)isDirectLocalReachable {
    return ds_probe_direct_local_lockdown();
}

- (BOOL)isLoopbackVPNActive {
    if (ds_probe_direct_local_lockdown()) {
        return YES;
    }
    struct ifaddrs *head = NULL;
    if (getifaddrs(&head) != 0 || !head) return NO;
    BOOL foundDirect107 = NO;
    BOOL hasOtherIPv4Utun = NO;
    for (struct ifaddrs *cur = head; cur != NULL; cur = cur->ifa_next) {
        if (!cur->ifa_name || strncmp(cur->ifa_name, "utun", 4) != 0) continue;
        if (!cur->ifa_addr || cur->ifa_addr->sa_family != AF_INET) continue;
        if ((cur->ifa_flags & IFF_UP) == 0) continue;
        char host[NI_MAXHOST] = {0};
        if (getnameinfo(cur->ifa_addr, cur->ifa_addr->sa_len, host, sizeof(host), NULL, 0, NI_NUMERICHOST) == 0) {
            if (strncmp(host, "10.7.", 5) == 0) {
                foundDirect107 = YES;
                break;
            }
            if (strncmp(host, "127.", 4) != 0 && host[0] != '\0') {
                hasOtherIPv4Utun = YES;
            }
        }
    }
    freeifaddrs(head);
    if (foundDirect107) return YES;
    if (hasOtherIPv4Utun) return ds_probe_tcp_loopback_fast();
    return NO;
}

- (BOOL)isLocalDevVPNInstalled {
    NSURL *u = [NSURL URLWithString:@"localdevvpn://"];
    return u ? [[UIApplication sharedApplication] canOpenURL:u] : NO;
}

- (BOOL)isWireGuardInstalled {
    // Official App Store WireGuard (com.wireguard.ios) does NOT register a `wireguard://` URL scheme
    // (it only registers CFBundleDocumentTypes for `.conf`), so canOpenURL("wireguard://") always returns NO.
    // Report YES whenever our built-in 127.0.0.1:51820 reflector is ready or WireGuard can be used via Loopback.conf.
    return YES;
}

- (NSString *)activeLoopbackProviderName {
    if (ds_probe_direct_local_lockdown()) {
        return @"Trực tiếp (Wi-Fi / Hotspot · 0 VPN)";
    }
    if ([self isLocalDevVPNInstalled]) {
        return @"LocalDevVPN › WireGuard";
    }
    return @"WireGuard";
}

static void ds_open_url_chain(NSArray<NSString *> *urls, NSUInteger idx) {
    if (idx >= urls.count) return;
    NSURL *u = [NSURL URLWithString:urls[idx]];
    if (!u) {
        ds_open_url_chain(urls, idx + 1);
        return;
    }
    [[UIApplication sharedApplication] openURL:u options:@{} completionHandler:^(BOOL ok) {
        if (!ok) {
            ds_open_url_chain(urls, idx + 1);
        }
    }];
}

- (void)openHotspotSettingsAndPendingRenew:(BOOL)triggerRenewOnReturn {
    if (triggerRenewOnReturn) {
        [[NSUserDefaults standardUserDefaults] setBool:YES forKey:kPrefPendingVPNRenew];
    }
    BOOL autoHotspotEnabled = [[NSUserDefaults standardUserDefaults] boolForKey:@"autoHotspotShortcutEnabled"];
    if (autoHotspotEnabled) {
        NSURLComponents *c = [NSURLComponents componentsWithString:@"shortcuts://x-callback-url/run-shortcut"];
        c.queryItems = @[
            [NSURLQueryItem queryItemWithName:@"name" value:@"AutoHotspot"],
            [NSURLQueryItem queryItemWithName:@"input" value:@"text"],
            [NSURLQueryItem queryItemWithName:@"text" value:@"on"],
            [NSURLQueryItem queryItemWithName:@"x-success" value:[NSString stringWithFormat:@"%@://resume", ds_url_scheme()]],
            [NSURLQueryItem queryItemWithName:@"x-error" value:[NSString stringWithFormat:@"%@://hotspot-setup", ds_url_scheme()]],
        ];
        NSURL *shortcutURL = c.URL;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (shortcutURL) {
                sDSAutoHotspotActivatedByApp = YES;
                [[UIApplication sharedApplication] openURL:shortcutURL options:@{} completionHandler:^(BOOL ok) {
                    if (!ok) {
                        sDSAutoHotspotActivatedByApp = NO;
                        ds_open_url_chain(@[@"App-Prefs:INTERNET_TETHERING", @"App-Prefs:root=INTERNET_TETHERING", UIApplicationOpenSettingsURLString], 0);
                    }
                }];
                return;
            }
            ds_open_url_chain(@[@"App-Prefs:INTERNET_TETHERING", @"App-Prefs:root=INTERNET_TETHERING", UIApplicationOpenSettingsURLString], 0);
        });
        return;
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        ds_open_url_chain(@[@"App-Prefs:INTERNET_TETHERING", @"App-Prefs:root=INTERNET_TETHERING", UIApplicationOpenSettingsURLString], 0);
    });
}

- (void)ensureWireGuardReflector {
    dispatch_async(self.workerQueue, ^{
        NSDictionary *res = [self invokeCoreOp:@"wg_loopback_start" payload:@{} interactive:NO];
        BOOL bound = [res[@"bound"] boolValue];
        NSString *err = [res[@"error"] isKindOfClass:[NSString class]] ? res[@"error"] : @"";
        dispatch_async(dispatch_get_main_queue(), ^{
            self.wgReflectorBound = bound;
            self.wgReflectorError = err;
            [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
        });
    });
}

- (NSURL *)wireGuardLoopbackConfigFileURL {
    NSString *name = ds_is_roothide_bundle() ? @"Dopamine-RH-Loopback.conf" : @"Dopamine-S-Loopback.conf";
    NSString *path = [NSTemporaryDirectory() stringByAppendingPathComponent:name];
    [kDSWireGuardLoopbackConf writeToFile:path atomically:YES encoding:NSUTF8StringEncoding error:nil];
    return [NSURL fileURLWithPath:path];
}

- (void)openWireGuardStore {
    NSURL *u = [NSURL URLWithString:kDSWireGuardStoreURL];
    if (u) [[UIApplication sharedApplication] openURL:u options:@{} completionHandler:nil];
}

- (NSString *)latestVariantIPAURLString {
    return ds_is_roothide_bundle()
        ? @"https://github.com/hongson117/Dopamine-S/releases/latest/download/Dopamine-RH.ipa"
        : @"https://github.com/hongson117/Dopamine-S/releases/latest/download/Dopamine-S.ipa";
}

- (void)openLocalDevVPNOrStoreAndPendingRenew:(BOOL)triggerRenewOnReturn {
    if (triggerRenewOnReturn) {
        [[NSUserDefaults standardUserDefaults] setBool:YES forKey:kPrefPendingVPNRenew];
    }
    NSURL *target = nil;
    if ([self isLocalDevVPNInstalled]) {
        target = [NSURL URLWithString:[NSString stringWithFormat:@"localdevvpn://enable?scheme=%@", ds_url_scheme()]];
    } else {
        // Official WireGuard has no URL scheme; open iOS Settings (VPN) or App Store fallback.
        NSURL *vpnSettings = [NSURL URLWithString:@"App-Prefs:root=General&path=VPN"];
        if (vpnSettings && [[UIApplication sharedApplication] canOpenURL:vpnSettings]) {
            target = vpnSettings;
        } else {
            target = [NSURL URLWithString:kDSWireGuardStoreURL];
        }
    }
    if (target) {
        [[UIApplication sharedApplication] openURL:target options:@{} completionHandler:nil];
    }
}

#pragma mark - Rust Core Calls

- (NSDictionary *)invokeCoreOp:(NSString *)op payload:(NSDictionary *)payload interactive:(BOOL)interactive {
    NSData *reqData = [NSJSONSerialization dataWithJSONObject:payload ?: @{} options:0 error:nil];
    NSString *reqStr = reqData ? [[NSString alloc] initWithData:reqData encoding:NSUTF8StringEncoding] : @"{}";
    char *raw = ds_call(op.UTF8String,
                        reqStr.UTF8String,
                        ds_c_event_callback,
                        interactive ? ds_c_prompt_callback : NULL,
                        (__bridge void *)self);
    if (!raw) {
        return @{@"ok": @NO, @"error": @"Lõi Rust không trả về dữ liệu."};
    }
    NSData *respData = [NSData dataWithBytes:raw length:strlen(raw)];
    ds_free(raw);
    NSDictionary *dict = [NSJSONSerialization JSONObjectWithData:respData options:0 error:nil];
    return [dict isKindOfClass:[NSDictionary class]] ? dict : @{@"ok": @NO, @"error": @"Phản hồi JSON không hợp lệ."};
}

- (DORenewProfileStatus *)currentProfileStatus {
    NSDictionary *res = [self invokeCoreOp:@"profile_status"
                                   payload:@{@"bundle_path": [NSBundle mainBundle].bundlePath ?: @""}
                               interactive:NO];
    DORenewProfileStatus *st = [[DORenewProfileStatus alloc] init];
    st.bundleID = [res[@"bundle_id"] isKindOfClass:[NSString class]] ? res[@"bundle_id"] : ([NSBundle mainBundle].bundleIdentifier ?: @"");
    st.teamID = [res[@"team_id"] isKindOfClass:[NSString class]] ? res[@"team_id"] : @"";
    st.applicationIdentifier = [res[@"application_identifier"] isKindOfClass:[NSString class]] ? res[@"application_identifier"] : @"";
    st.profileUUID = [res[@"profile_uuid"] isKindOfClass:[NSString class]] ? res[@"profile_uuid"] : @"";
    st.isTrollStore = [res[@"is_trollstore"] boolValue];
    st.hasProfile = [res[@"has_profile"] boolValue];

    int64_t embeddedExp = [res[@"expires_unix"] longLongValue];
    int64_t fastExp = (int64_t)[[NSUserDefaults standardUserDefaults] doubleForKey:kPrefFastExpiresUnix];
    int64_t effectiveExp = MAX(embeddedExp, fastExp);
    st.embeddedExpiresUnix = embeddedExp;
    st.expiresUnix = effectiveExp;

    int64_t now = (int64_t)[[NSDate date] timeIntervalSince1970];
    if (embeddedExp > 0) {
        st.embeddedRemainingDays = MAX(0.0, (double)(embeddedExp - now) / 86400.0);
    } else {
        st.embeddedRemainingDays = 0.0;
    }
    if (effectiveExp > 0) {
        st.hasProfile = YES;
        st.isExpired = (now >= effectiveExp) || (embeddedExp > 0 && now >= embeddedExp);
        st.remainingDays = MAX(0.0, (double)(effectiveExp - now) / 86400.0);
    }
    return st;
}

- (void)probeDeviceWithCompletion:(void (^)(BOOL ok, NSString *message))completion {
    [self ingestUSBStagedFilesIfNeeded];
    dispatch_async(self.workerQueue, ^{
        NSDictionary *res = [self invokeCoreOp:@"host_device"
                                       payload:@{
                                           @"host": @"10.7.0.1",
                                           @"pairing_path": [self pairingFilePath],
                                           @"budget_seconds": @20,
                                       }
                                   interactive:NO];
        BOOL ok = [res[@"ok"] boolValue];
        NSString *msg = nil;
        if (ok && [res[@"device"] isKindOfClass:[NSDictionary class]]) {
            NSDictionary *d = res[@"device"];
            msg = [NSString stringWithFormat:@"Kết nối OK: %@ (iOS %@ · %@)",
                   d[@"name"] ?: @"iPhone/iPad",
                   d[@"ios"] ?: @"?",
                   d[@"mode"] ?: @"lockdown"];
        } else {
            msg = [res[@"error"] isKindOfClass:[NSString class]] ? res[@"error"] : @"Không kết nối được 10.7.0.1.";
        }
        [self appendLog:msg];
        dispatch_async(dispatch_get_main_queue(), ^{
            if (completion) completion(ok, msg);
        });
    });
}

- (void)renewNowInteractive:(BOOL)interactive
         forceFullReinstall:(BOOL)forceFull
                 completion:(nullable void (^)(BOOL ok, NSString *message))completion {
    [self runRenewWithInteractive:interactive
                        forceFull:forceFull
                  overrideIPAPath:nil
                    budgetSeconds:interactive ? 240 : 90
                       completion:completion];
}

- (void)runRenewWithInteractive:(BOOL)interactive
                      forceFull:(BOOL)forceFull
                overrideIPAPath:(nullable NSString *)overrideIPAPath
                  budgetSeconds:(int)budgetSeconds
                     completion:(nullable void (^)(BOOL ok, NSString *message))completion {
    if (self.isBusy && overrideIPAPath.length == 0) {
        if (completion) completion(NO, @"Đang có tác vụ gia hạn chạy.");
        return;
    }
    [self ingestUSBStagedFilesIfNeeded];

    NSString *appleID = self.savedAppleID ?: @"";
    NSString *password = [self readKeychainPassword] ?: @"";
    if (appleID.length == 0 || password.length == 0) {
        NSString *err = @"Chưa đăng nhập Apple ID trong mục Tự gia hạn.";
        dispatch_async(dispatch_get_main_queue(), ^{
            self.isBusy = NO;
            self.lastError = err;
            [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
            if (completion) completion(NO, err);
        });
        return;
    }
    if (!self.hasPairingFile) {
        NSString *err = @"Chưa có file ghép nối (pairing.plist). Hãy chạy bộ cài USB 1 lần trên máy tính.";
        dispatch_async(dispatch_get_main_queue(), ^{
            self.isBusy = NO;
            self.lastError = err;
            [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
            if (completion) completion(NO, err);
        });
        return;
    }

    BOOL isGitHubUpgrade = (overrideIPAPath.length > 0);
    NSString *opID = NSUUID.UUID.UUIDString;
    self.activeOpID = opID;
    self.isBusy = YES;
    self.lastError = nil;
    self.progressStage = isGitHubUpgrade
        ? [NSString stringWithFormat:@"Đang ký & nâng cấp %@ từ bản tải GitHub…", self.appDisplayTitle]
        : [NSString stringWithFormat:@"Đang khởi động gia hạn %@…", self.appDisplayTitle];
    if (!isGitHubUpgrade) {
        self.progressFraction = 0.02;
    }
    [self postStatusDidChangeOnMainThread];

    NSString *bundlePath = [NSBundle mainBundle].bundlePath ?: @"";
    NSString *storageDir = [self privateStoragePath];
    NSString *pairingPath = [self pairingFilePath];

    dispatch_async(self.workerQueue, ^{
        NSMutableDictionary *req = [@{
            @"op_id": opID,
            @"bundle_path": bundlePath,
            @"storage_dir": storageDir,
            @"pairing_path": pairingPath,
            @"host": @"10.7.0.1",
            @"apple_id": appleID,
            @"password": password,
            @"interactive": @(interactive),
            @"force_full_reinstall": @(forceFull || isGitHubUpgrade),
            @"budget_seconds": @(budgetSeconds),
        } mutableCopy];
        if (isGitHubUpgrade) {
            req[@"override_ipa_path"] = overrideIPAPath;
        }
        NSDictionary *res = [self invokeCoreOp:@"self_renew" payload:req interactive:interactive];
        if (isGitHubUpgrade) {
            [[NSFileManager defaultManager] removeItemAtPath:overrideIPAPath error:nil];
        }
        BOOL ok = [res[@"ok"] boolValue];
        BOOL fast = [res[@"fast_refresh"] boolValue];
        BOOL needsFullResign = [res[@"needs_full_resign"] boolValue];
        BOOL migrated = [res[@"migrated"] boolValue];
        BOOL transferred = [res[@"transferred_setup"] boolValue];
        NSString *newBundleID = [res[@"bundle_id"] isKindOfClass:[NSString class]] ? res[@"bundle_id"] : @"";
        int64_t expUnix = [res[@"expires_unix"] longLongValue];
        NSString *msg = nil;

        if (ok) {
            if (isGitHubUpgrade) {
                msg = [NSString stringWithFormat:@"Đã tải, ký và nâng cấp %@ lên bản mới từ GitHub thành công! (Giữ nguyên dữ liệu & chứng chỉ 7 ngày)", self.appDisplayTitle];
            } else if (migrated) {
                msg = transferred
                    ? [NSString stringWithFormat:@"Đã chuyển sang bản %@ ký bằng Apple ID miễn phí (%@) và tự chép sẵn file ghép nối + khóa ký!\n\nHãy mở icon %@ mới trên Màn hình chính để tự gia hạn 7 ngày hàng ngày (có thể xóa bản chứng chỉ cũ).", self.appDisplayTitle, newBundleID, self.appDisplayTitle]
                    : [NSString stringWithFormat:@"Đã cài xong bản %@ ký bằng Apple ID miễn phí (%@)! Hãy mở icon %@ mới trên Màn hình chính và nhập file ghép nối để tự gia hạn 7 ngày hàng ngày.", self.appDisplayTitle, newBundleID, self.appDisplayTitle];
            } else {
                msg = fast
                    ? @"Gia hạn nhanh 7 ngày thành công (misagent — không cần khởi động lại app)."
                    : [NSString stringWithFormat:@"Đã ký lại đầy đủ và cài đè %@ (7 ngày) thành công!", self.appDisplayTitle];
            }
        } else {
            msg = [res[@"error"] isKindOfClass:[NSString class]] ? res[@"error"] : @"Gia hạn thất bại.";
        }
        [self appendLog:[NSString stringWithFormat:@"[%@] %@", ok ? @"OK" : @"ERR", msg]];

        dispatch_async(dispatch_get_main_queue(), ^{
            self.isBusy = NO;
            self.activeOpID = nil;
            self.progressFraction = ok ? 1.0 : 0.0;
            self.progressStage = msg;
            if (ok) {
                int64_t now = (int64_t)[[NSDate date] timeIntervalSince1970];
                self.lastRenewedUnix = now;
                self.lastRenewWasFast = fast;
                self.lastSuccessSummary = msg;
                self.lastError = nil;
                NSUserDefaults *ud = [NSUserDefaults standardUserDefaults];
                [ud setDouble:(double)now forKey:kPrefLastRenewUnix];
                [ud setBool:fast forKey:kPrefLastRenewFast];
                [ud setObject:msg forKey:kPrefLastSuccessSummary];
                if (expUnix > 0) {
                    [ud setDouble:(double)expUnix forKey:kPrefFastExpiresUnix];
                }
                if (needsFullResign) {
                    [self appendLog:@"[AUTO-BG] embedded.mobileprovision ≤ 3 ngày — đặt lịch BGProcessing khẩn sau 60s để ký lại đầy đủ."];
                    [self scheduleUrgentProcessingCheck];
                }
            } else {
                self.lastError = msg;
            }
            [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
            if (completion) completion(ok, msg);
        });
    });
}

- (void)cancelCurrentOperation {
    if (self.activeDownloadTask) {
        [self.activeDownloadTask cancel];
        self.activeDownloadTask = nil;
    }
    NSString *opID = self.activeOpID;
    if (opID.length > 0) {
        ds_cancel(opID.UTF8String);
    }
}

#pragma mark - GitHub Self-Update (Rootless & RootHide)

static NSArray<NSNumber *> *ds_parse_tag_components(NSString *tag) {
    NSString *clean = [tag.lowercaseString stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
    if ([clean hasPrefix:@"v"]) clean = [clean substringFromIndex:1];
    // Split main semver (e.g. 3.0.13) and -sN build number (e.g. -s10)
    NSInteger major = 0, minor = 0, patch = 0, sBuild = 0;
    NSArray<NSString *> *dashParts = [clean componentsSeparatedByString:@"-"];
    NSArray<NSString *> *dots = [dashParts.firstObject componentsSeparatedByString:@"."];
    if (dots.count > 0) major = dots[0].integerValue;
    if (dots.count > 1) minor = dots[1].integerValue;
    if (dots.count > 2) patch = dots[2].integerValue;
    for (NSUInteger i = 1; i < dashParts.count; i++) {
        NSString *p = dashParts[i];
        if ([p hasPrefix:@"s"] && p.length > 1) {
            sBuild = [[p substringFromIndex:1] integerValue];
            break;
        }
    }
    return @[@(major), @(minor), @(patch), @(sBuild)];
}

static BOOL ds_is_tag_newer(NSString *candidateTag, NSString *currentTag) {
    if (candidateTag.length == 0 || [candidateTag isEqualToString:currentTag]) return NO;
    NSArray<NSNumber *> *a = ds_parse_tag_components(candidateTag);
    NSArray<NSNumber *> *b = ds_parse_tag_components(currentTag);
    for (NSUInteger i = 0; i < 4; i++) {
        NSComparisonResult r = [a[i] compare:b[i]];
        if (r == NSOrderedDescending) return YES;
        if (r == NSOrderedAscending) return NO;
    }
    return NO;
}

static NSString * _Nullable ds_streaming_sha256_of_file(NSString *path) {
    NSInputStream *stream = [NSInputStream inputStreamWithFileAtPath:path];
    if (!stream) return nil;
    [stream open];
    CC_SHA256_CTX ctx;
    CC_SHA256_Init(&ctx);
    uint8_t buf[65536];
    while (stream.hasBytesAvailable) {
        NSInteger n = [stream read:buf maxLength:sizeof(buf)];
        if (n < 0) {
            [stream close];
            return nil;
        }
        if (n == 0) break;
        CC_SHA256_Update(&ctx, buf, (CC_LONG)n);
    }
    [stream close];
    unsigned char digest[CC_SHA256_DIGEST_LENGTH];
    CC_SHA256_Final(digest, &ctx);
    NSMutableString *hex = [NSMutableString stringWithCapacity:CC_SHA256_DIGEST_LENGTH * 2];
    for (int i = 0; i < CC_SHA256_DIGEST_LENGTH; i++) {
        [hex appendFormat:@"%02x", digest[i]];
    }
    return hex;
}

static NSString * _Nullable ds_extract_sha256_for_filename(NSString *sumsText, NSString *filename) {
    if (sumsText.length == 0 || filename.length == 0) return nil;
    NSArray<NSString *> *lines = [sumsText componentsSeparatedByCharactersInSet:[NSCharacterSet newlineCharacterSet]];
    for (NSString *raw in lines) {
        NSString *line = [raw stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceCharacterSet]];
        if (line.length < 66) continue;
        if ([line hasSuffix:filename]) {
            NSString *sha = [[line substringToIndex:64] lowercaseString];
            NSCharacterSet *nonHex = [[NSCharacterSet characterSetWithCharactersInString:@"0123456789abcdef"] invertedSet];
            if ([sha rangeOfCharacterFromSet:nonHex].location == NSNotFound) {
                return sha;
            }
        }
    }
    return nil;
}

- (void)checkGitHubUpdateForce:(BOOL)force
                    completion:(nullable void (^)(DOGitHubUpdateInfo * _Nullable info, NSString * _Nullable errorMessage))completion {
    if (self.isCheckingUpdate) {
        if (completion) completion(self.latestUpdateInfo, nil);
        return;
    }
    NSUserDefaults *ud = [NSUserDefaults standardUserDefaults];
    int64_t now = (int64_t)[[NSDate date] timeIntervalSince1970];
    int64_t lastCheck = (int64_t)[ud doubleForKey:kPrefLastUpdateCheckUnix];
    if (!force && self.latestUpdateInfo && (now - lastCheck) < (6 * 3600)) {
        if (completion) completion(self.latestUpdateInfo, nil);
        return;
    }

    self.isCheckingUpdate = YES;
    [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];

    NSString *repo = [self githubRepoSlug];
    NSURL *apiURL = [NSURL URLWithString:[NSString stringWithFormat:@"https://api.github.com/repos/%@/releases/latest", repo]];
    NSMutableURLRequest *req = [NSMutableURLRequest requestWithURL:apiURL cachePolicy:NSURLRequestReloadIgnoringLocalCacheData timeoutInterval:20.0];
    [req setValue:@"application/vnd.github+json" forHTTPHeaderField:@"Accept"];
    [req setValue:@"Dopamine-S-Updater/1.0" forHTTPHeaderField:@"User-Agent"];

    BOOL isRH = self.isRootHideVariant;
    DORenewProfileStatus *st = [self currentProfileStatus];
    BOOL isTroll = st.isTrollStore;
    NSString *curTag = self.currentReleaseTag;

    NSURLSessionDataTask *task = [[NSURLSession sharedSession] dataTaskWithRequest:req completionHandler:^(NSData * _Nullable data, NSURLResponse * _Nullable response, NSError * _Nullable err) {
        void (^finish)(DOGitHubUpdateInfo * _Nullable, NSString * _Nullable) = ^(DOGitHubUpdateInfo * _Nullable outInfo, NSString * _Nullable outErr) {
            dispatch_async(dispatch_get_main_queue(), ^{
                self.isCheckingUpdate = NO;
                if (outInfo) {
                    self.latestUpdateInfo = outInfo;
                    [[NSUserDefaults standardUserDefaults] setDouble:(double)[[NSDate date] timeIntervalSince1970] forKey:kPrefLastUpdateCheckUnix];
                }
                [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
                if (completion) completion(outInfo, outErr);
            });
        };

        if (err || !data) {
            finish(nil, [NSString stringWithFormat:@"Không kết nối được GitHub: %@", err.localizedDescription ?: @"lỗi mạng"]);
            return;
        }
        NSHTTPURLResponse *http = [response isKindOfClass:[NSHTTPURLResponse class]] ? (NSHTTPURLResponse *)response : nil;
        if (http && http.statusCode >= 400) {
            finish(nil, [NSString stringWithFormat:@"GitHub API trả HTTP %ld.", (long)http.statusCode]);
            return;
        }
        NSDictionary *json = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        if (![json isKindOfClass:[NSDictionary class]]) {
            finish(nil, @"Phản hồi GitHub JSON không hợp lệ.");
            return;
        }
        NSString *latestTag = [json[@"tag_name"] isKindOfClass:[NSString class]] ? json[@"tag_name"] : @"";
        NSString *title = [json[@"name"] isKindOfClass:[NSString class]] ? json[@"name"] : latestTag;
        NSString *notes = [json[@"body"] isKindOfClass:[NSString class]] ? json[@"body"] : @"";
        NSArray *assets = [json[@"assets"] isKindOfClass:[NSArray class]] ? json[@"assets"] : @[];

        NSString *wantExt = isTroll ? @".tipa" : @".ipa";
        NSString *wantName = isRH
            ? [@"Dopamine-S-Roothide" stringByAppendingString:wantExt]
            : [@"Dopamine-S" stringByAppendingString:wantExt];
        NSString *wantSums = isRH ? @"SHA256SUMS-roothide.txt" : @"SHA256SUMS.txt";

        NSDictionary *matchedAsset = nil;
        NSString *sumsURL = nil;
        for (id item in assets) {
            if (![item isKindOfClass:[NSDictionary class]]) continue;
            NSString *n = [item[@"name"] isKindOfClass:[NSString class]] ? item[@"name"] : @"";
            NSString *u = [item[@"browser_download_url"] isKindOfClass:[NSString class]] ? item[@"browser_download_url"] : @"";
            if ([n isEqualToString:wantName] && u.length > 0) {
                matchedAsset = item;
            } else if ([n isEqualToString:wantSums] && u.length > 0) {
                sumsURL = u;
            }
        }
        if (!matchedAsset) {
            finish(nil, [NSString stringWithFormat:@"Bản %@ trên GitHub chưa có tệp %@.", latestTag.length ? latestTag : @"mới nhất", wantName]);
            return;
        }

        DOGitHubUpdateInfo *info = [[DOGitHubUpdateInfo alloc] init];
        info.currentTag = curTag;
        info.latestTag = latestTag;
        info.releaseTitle = title;
        info.releaseNotes = notes;
        info.assetName = wantName;
        info.downloadURL = matchedAsset[@"browser_download_url"] ?: @"";
        info.assetSizeBytes = [matchedAsset[@"size"] longLongValue];
        info.isNewer = ds_is_tag_newer(latestTag, curTag);
        info.isTrollStoreAsset = isTroll;

        if (sumsURL.length > 0) {
            NSURL *su = [NSURL URLWithString:sumsURL];
            NSURLSessionDataTask *stask = [[NSURLSession sharedSession] dataTaskWithURL:su completionHandler:^(NSData * _Nullable sdata, NSURLResponse * _Nullable sresp, NSError * _Nullable serr) {
                (void)sresp; (void)serr;
                if (sdata.length > 0) {
                    NSString *txt = [[NSString alloc] initWithData:sdata encoding:NSUTF8StringEncoding];
                    info.expectedSHA256 = ds_extract_sha256_for_filename(txt, wantName);
                }
                finish(info, nil);
            }];
            [stask resume];
        } else {
            finish(info, nil);
        }
    }];
    [task resume];
}

- (void)installGitHubUpdate:(DOGitHubUpdateInfo *)info
                 completion:(nullable void (^)(BOOL ok, NSString *message))completion {
    if (!info || info.downloadURL.length == 0) {
        if (completion) completion(NO, @"Thiếu thông tin bản cập nhật GitHub.");
        return;
    }
    if (self.isBusy) {
        if (completion) completion(NO, @"Đang có tác vụ khác đang chạy.");
        return;
    }

    if (info.isTrollStoreAsset) {
        NSString *enc = [info.downloadURL stringByAddingPercentEncodingWithAllowedCharacters:[NSCharacterSet URLQueryAllowedCharacterSet]];
        NSURL *tsURL = [NSURL URLWithString:[NSString stringWithFormat:@"apple-magnifier://install?url=%@", enc ?: @""]];
        if (tsURL && [[UIApplication sharedApplication] canOpenURL:tsURL]) {
            [self appendLog:[NSString stringWithFormat:@"[UPDATE] Chuyển %@ sang TrollStore cài trực tiếp.", info.latestTag]];
            [[UIApplication sharedApplication] openURL:tsURL options:@{} completionHandler:nil];
            if (completion) completion(YES, [NSString stringWithFormat:@"Đã mở TrollStore để cài %@ (%@).", info.latestTag, info.assetName]);
            return;
        }
        NSURL *webURL = [NSURL URLWithString:info.downloadURL];
        if (webURL) [[UIApplication sharedApplication] openURL:webURL options:@{} completionHandler:nil];
        if (completion) completion(YES, @"Đã mở trình duyệt tải gói .tipa mới.");
        return;
    }

    [self ingestUSBStagedFilesIfNeeded];
    if (self.savedAppleID.length == 0 || !self.hasSavedPassword) {
        if (completion) completion(NO, @"Chưa đăng nhập Apple ID trong mục Tự gia hạn — hãy đăng nhập trước khi nâng cấp.");
        return;
    }
    if (!self.hasPairingFile) {
        if (completion) completion(NO, @"Chưa có file ghép nối (pairing.plist) — hãy nhập file hoặc chạy bộ cài USB 1 lần trước khi nâng cấp.");
        return;
    }

    if (![self isLoopbackVPNActive]) {
        self.pendingVPNUpdateInfo = info;
        [self appendLog:[NSString stringWithFormat:@"[UPDATE] Bật LocalDevVPN trước khi tải & nâng cấp lên %@.", info.latestTag]];
        [self openLocalDevVPNOrStoreAndPendingRenew:NO];
        return;
    }

    self.isBusy = YES;
    self.lastError = nil;
    self.progressFraction = 0.03;
    self.progressStage = [NSString stringWithFormat:@"Đang tải %@ (%@) từ GitHub…", info.assetName, info.latestTag];
    [self appendLog:[NSString stringWithFormat:@"[UPDATE] Bắt đầu tải %@ (%@) từ GitHub.", info.assetName, info.latestTag]];
    [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];

    NSURLSessionConfiguration *cfg = [NSURLSessionConfiguration ephemeralSessionConfiguration];
    cfg.timeoutIntervalForRequest = 30.0;
    cfg.timeoutIntervalForResource = 300.0;
    NSURLSession *dlSession = [NSURLSession sessionWithConfiguration:cfg delegate:self delegateQueue:nil];

    __weak typeof(self) weakSelf = self;
    self.downloadFinishedBlock = ^(NSURL * _Nullable tempFile, NSError * _Nullable err) {
        [dlSession finishTasksAndInvalidate];
        __strong typeof(weakSelf) strongSelf = weakSelf;
        if (!strongSelf) return;
        strongSelf.activeDownloadTask = nil;

        if (err || !tempFile) {
            NSString *msg = [NSString stringWithFormat:@"Tải %@ từ GitHub thất bại: %@", info.assetName, err.localizedDescription ?: @"đã hủy"];
            [strongSelf appendLog:[NSString stringWithFormat:@"[ERR] %@", msg]];
            dispatch_async(dispatch_get_main_queue(), ^{
                strongSelf.isBusy = NO;
                strongSelf.lastError = msg;
                strongSelf.progressStage = msg;
                strongSelf.progressFraction = 0.0;
                [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:strongSelf];
                if (completion) completion(NO, msg);
            });
            return;
        }

        NSString *dstPath = [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"gh-update-%@.ipa", NSUUID.UUID.UUIDString]];
        [[NSFileManager defaultManager] removeItemAtPath:dstPath error:nil];
        NSError *moveErr = nil;
        if (![[NSFileManager defaultManager] moveItemAtPath:tempFile.path toPath:dstPath error:&moveErr]) {
            NSString *msg = [NSString stringWithFormat:@"Không lưu được tệp IPA tải về: %@", moveErr.localizedDescription ?: @"?"];
            [strongSelf appendLog:[NSString stringWithFormat:@"[ERR] %@", msg]];
            dispatch_async(dispatch_get_main_queue(), ^{
                strongSelf.isBusy = NO;
                strongSelf.lastError = msg;
                strongSelf.progressStage = msg;
                [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:strongSelf];
                if (completion) completion(NO, msg);
            });
            return;
        }

        if (info.expectedSHA256.length == 64) {
            dispatch_async(dispatch_get_main_queue(), ^{
                strongSelf.progressStage = @"Đang kiểm tra toàn vẹn SHA-256 gói tải từ GitHub…";
                strongSelf.progressFraction = 0.44;
                [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:strongSelf];
            });
            NSString *actual = ds_streaming_sha256_of_file(dstPath);
            if (!actual || ![actual.lowercaseString isEqualToString:info.expectedSHA256.lowercaseString]) {
                [[NSFileManager defaultManager] removeItemAtPath:dstPath error:nil];
                NSString *msg = @"Mã băm SHA-256 không khớp với SHA256SUMS trên GitHub — đã hủy cài đặt để đảm bảo an toàn.";
                [strongSelf appendLog:[NSString stringWithFormat:@"[ERR] %@ (got=%@ expected=%@)", msg, actual ?: @"nil", info.expectedSHA256]];
                dispatch_async(dispatch_get_main_queue(), ^{
                    strongSelf.isBusy = NO;
                    strongSelf.lastError = msg;
                    strongSelf.progressStage = msg;
                    strongSelf.progressFraction = 0.0;
                    [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:strongSelf];
                    if (completion) completion(NO, msg);
                });
                return;
            }
            [strongSelf appendLog:[NSString stringWithFormat:@"[UPDATE] Xác thực SHA-256 OK (%@…)", [actual substringToIndex:12]]];
        }

        dispatch_async(dispatch_get_main_queue(), ^{
            strongSelf.progressFraction = 0.48;
            [strongSelf runRenewWithInteractive:YES
                                      forceFull:YES
                                overrideIPAPath:dstPath
                                  budgetSeconds:300
                                     completion:completion];
        });
    };

    NSMutableURLRequest *dlReq = [NSMutableURLRequest requestWithURL:[NSURL URLWithString:info.downloadURL]];
    [dlReq setValue:@"Dopamine-S-Updater/1.0" forHTTPHeaderField:@"User-Agent"];
    self.activeDownloadTask = [dlSession downloadTaskWithRequest:dlReq];
    [self.activeDownloadTask resume];
}

- (void)URLSession:(NSURLSession *)session
      downloadTask:(NSURLSessionDownloadTask *)downloadTask
      didWriteData:(int64_t)bytesWritten
 totalBytesWritten:(int64_t)totalBytesWritten
totalBytesExpectedToWrite:(int64_t)totalBytesExpectedToWrite {
    (void)session; (void)downloadTask; (void)bytesWritten;
    if (totalBytesExpectedToWrite > 0) {
        double pct = (double)totalBytesWritten / (double)totalBytesExpectedToWrite;
        double mbDone = (double)totalBytesWritten / (1024.0 * 1024.0);
        double mbTotal = (double)totalBytesExpectedToWrite / (1024.0 * 1024.0);
        dispatch_async(dispatch_get_main_queue(), ^{
            self.progressFraction = 0.03 + 0.40 * MIN(1.0, MAX(0.0, pct));
            self.progressStage = [NSString stringWithFormat:@"Đang tải bản mới từ GitHub… %.1f / %.1f MB (%.0f%%)", mbDone, mbTotal, pct * 100.0];
            [[NSNotificationCenter defaultCenter] postNotificationName:DORenewStatusDidChangeNotification object:self];
        });
    }
}

- (void)URLSession:(NSURLSession *)session
      downloadTask:(NSURLSessionDownloadTask *)downloadTask
didFinishDownloadingToURL:(NSURL *)location {
    (void)session; (void)downloadTask;
    // Move out of ephemeral URLSession temp path synchronously before delegate returns!
    NSString *heldPath = [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"dl-hold-%@.ipa", NSUUID.UUID.UUIDString]];
    [[NSFileManager defaultManager] removeItemAtPath:heldPath error:nil];
    NSError *err = nil;
    BOOL ok = [[NSFileManager defaultManager] moveItemAtPath:location.path toPath:heldPath error:&err];
    void (^cb)(NSURL * _Nullable, NSError * _Nullable) = self.downloadFinishedBlock;
    self.downloadFinishedBlock = nil;
    if (cb) {
        cb(ok ? [NSURL fileURLWithPath:heldPath] : nil, ok ? nil : err);
    }
}

- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task didCompleteWithError:(nullable NSError *)error {
    (void)session; (void)task;
    if (!error) return;
    void (^cb)(NSURL * _Nullable, NSError * _Nullable) = self.downloadFinishedBlock;
    self.downloadFinishedBlock = nil;
    if (cb) {
        cb(nil, error);
    }
}

#pragma mark - Diagnostic Log

- (void)appendLog:(NSString *)line {
    if (line.length == 0) return;
    @synchronized (self) {
        NSDateFormatter *df = [[NSDateFormatter alloc] init];
        df.dateFormat = @"yyyy-MM-dd HH:mm:ss";
        NSString *entry = [NSString stringWithFormat:@"[%@] %@\n", [df stringFromDate:[NSDate date]], line];
        NSString *path = [self logFilePath];
        NSMutableString *existing = [NSMutableString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:nil] ?: [NSMutableString string];
        [existing appendString:entry];
        if (existing.length > 48000) {
            [existing deleteCharactersInRange:NSMakeRange(0, existing.length - 32000)];
        }
        [existing writeToFile:path atomically:YES encoding:NSUTF8StringEncoding error:nil];
        NSURL *url = [NSURL fileURLWithPath:path];
        [url setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:nil];
    }
}

- (NSString *)readDiagnosticLog {
    NSString *text = [NSString stringWithContentsOfFile:[self logFilePath] encoding:NSUTF8StringEncoding error:nil];
    return text.length > 0 ? text : @"(Chưa có nhật ký gia hạn)";
}

@end
