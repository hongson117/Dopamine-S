#import <Foundation/Foundation.h>
#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

extern NSNotificationName const DORenewStatusDidChangeNotification;

@interface DORenewProfileStatus : NSObject
@property (nonatomic, copy) NSString *bundleID;
@property (nonatomic, copy) NSString *teamID;
@property (nonatomic, copy) NSString *applicationIdentifier;
@property (nonatomic, copy) NSString *profileUUID;
@property (nonatomic, assign) BOOL isTrollStore;
@property (nonatomic, assign) BOOL hasProfile;
@property (nonatomic, assign) int64_t expiresUnix;
@property (nonatomic, assign) double remainingDays;
@property (nonatomic, assign) int64_t embeddedExpiresUnix;
@property (nonatomic, assign) double embeddedRemainingDays;
@property (nonatomic, assign) BOOL isExpired;
@end

@interface DOGitHubUpdateInfo : NSObject
@property (nonatomic, copy) NSString *currentTag;
@property (nonatomic, copy) NSString *latestTag;
@property (nonatomic, copy) NSString *releaseTitle;
@property (nonatomic, copy) NSString *releaseNotes;
@property (nonatomic, copy) NSString *assetName;
@property (nonatomic, copy) NSString *downloadURL;
@property (nonatomic, copy, nullable) NSString *expectedSHA256;
@property (nonatomic, assign) int64_t assetSizeBytes;
@property (nonatomic, assign) BOOL isNewer;
@property (nonatomic, assign) BOOL isTrollStoreAsset;
@end

@interface DORenewManager : NSObject

+ (instancetype)sharedManager;

@property (nonatomic, readonly) BOOL isRootHideVariant;
@property (nonatomic, readonly, copy) NSString *urlScheme;
@property (nonatomic, readonly, copy) NSString *appDisplayTitle;
@property (nonatomic, readonly, copy) NSString *currentReleaseTag;
@property (nonatomic, readonly, strong, nullable) DOGitHubUpdateInfo *latestUpdateInfo;
@property (nonatomic, readonly) BOOL isCheckingUpdate;
@property (nonatomic, readonly) BOOL isBusy;
@property (nonatomic, readonly, copy) NSString *progressStage;
@property (nonatomic, readonly) double progressFraction;
@property (nonatomic, readonly, copy, nullable) NSString *lastError;
@property (nonatomic, readonly, copy, nullable) NSString *lastSuccessSummary;
@property (nonatomic, readonly) int64_t lastRenewedUnix;
@property (nonatomic, readonly) BOOL lastRenewWasFast;

@property (nonatomic, assign) BOOL dailyAutoRenewEnabled;
@property (nonatomic, copy, nullable) NSString *savedAppleID;
@property (nonatomic, readonly) BOOL hasSavedPassword;
@property (nonatomic, readonly) BOOL hasPairingFile;
@property (nonatomic, readonly, copy) NSString *pairingModeLabel;
@property (nonatomic, readonly) BOOL wgReflectorBound;
@property (nonatomic, readonly, copy, nullable) NSString *wgReflectorError;

/// Called from DOAppDelegate didFinishLaunchingWithOptions.
- (void)applicationDidFinishLaunching;

/// Called from DOSceneDelegate sceneDidBecomeActive.
- (void)applicationDidBecomeActive;

/// Called from DOSceneDelegate openURLContexts (handles dopamine-s://refresh & LocalDevVPN callback).
- (BOOL)handleIncomingURL:(NSURL *)url;

/// Read current embedded profile + last fast-renewed expiry.
- (DORenewProfileStatus *)currentProfileStatus;

/// Loopback transport (zero-VPN Wi-Fi/Hotspot lo0 priority, LocalDevVPN / WireGuard fallback) helpers.
- (BOOL)isDirectLocalReachable;
- (BOOL)isLoopbackVPNActive;
- (BOOL)isLocalDevVPNInstalled;
- (BOOL)isWireGuardInstalled;
- (NSString *)activeLoopbackProviderName;
- (void)openHotspotSettingsAndPendingRenew:(BOOL)triggerRenewOnReturn;
- (void)openLocalDevVPNOrStoreAndPendingRenew:(BOOL)triggerRenewOnReturn;
- (void)ensureWireGuardReflector;
- (NSURL *)wireGuardLoopbackConfigFileURL;
- (void)openWireGuardStore;
- (void)openAShellMiniStore;
- (NSString *)latestVariantIPAURLString;

/// Save / clear Apple ID credentials in independent Dopamine-S Keychain.
- (void)saveAppleID:(NSString *)appleID password:(NSString *)password;
- (void)clearSavedCredentials;

/// Import & validate a pairing.plist / .mobiledevicepairing file picked via Files app.
- (BOOL)importPairingFileFromURL:(NSURL *)url errorMessage:(NSString * _Nullable * _Nullable)outError;

/// Probe 10.7.0.1 device over Classic Lockdown (iOS 15-16) or RemotePairing (iOS 17-26).
- (void)probeDeviceWithCompletion:(void (^)(BOOL ok, NSString *message))completion;

/// Run standalone 1-slot self-renewal.
- (void)renewNowInteractive:(BOOL)interactive
         forceFullReinstall:(BOOL)forceFull
                 completion:(nullable void (^)(BOOL ok, NSString *message))completion;

/// Check latest release on GitHub (`hongson117/Dopamine-S`) for this variant (Rootless / RootHide).
- (void)checkGitHubUpdateForce:(BOOL)force
                    completion:(nullable void (^)(DOGitHubUpdateInfo * _Nullable info, NSString * _Nullable errorMessage))completion;

/// Download, verify SHA-256, sign with saved Apple ID, and upgrade in-place (or open TrollStore for .tipa).
- (void)installGitHubUpdate:(DOGitHubUpdateInfo *)info
                 completion:(nullable void (^)(BOOL ok, NSString *message))completion;

/// Cancel active operation.
- (void)cancelCurrentOperation;

/// Diagnostic logs (stored outside Documents and excluded from backup).
- (NSString *)readDiagnosticLog;
- (void)appendLog:(NSString *)line;

/// Host view controller used to present 2FA / revoke-cert prompts during interactive renewal.
@property (nonatomic, weak, nullable) UIViewController *presenterViewController;

@end

NS_ASSUME_NONNULL_END
