#import "DORenewViewController.h"
#import "DORenewManager.h"
#import "DOAdBannerView.h"
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

@interface DORenewViewController () <UIDocumentPickerDelegate>
@property (nonatomic, strong) UIScrollView *scrollView;
@property (nonatomic, strong) UIStackView *stackView;

@property (nonatomic, strong) UILabel *expiryHeadlineLabel;
@property (nonatomic, strong) UILabel *identityDetailLabel;
@property (nonatomic, strong) UILabel *vpnStatusLabel;
@property (nonatomic, strong) UILabel *wgReflectorLabel;
@property (nonatomic, strong) UILabel *pairingStatusLabel;
@property (nonatomic, strong) UILabel *appleIDLabel;
@property (nonatomic, strong) UILabel *progressLabel;
@property (nonatomic, strong) UIProgressView *progressBar;
@property (nonatomic, strong) UIButton *renewNowButton;
@property (nonatomic, strong) UIButton *fullResignButton;
@property (nonatomic, strong) UIButton *vpnButton;
@property (nonatomic, strong) UIButton *wgExportButton;
@property (nonatomic, strong) UISwitch *dailySwitch;
@property (nonatomic, strong) UILabel *updateStatusLabel;
@property (nonatomic, strong) UIButton *checkUpdateButton;
@property (nonatomic, strong) UIButton *installUpdateButton;
@property (nonatomic, strong) DOAdBannerView *adBannerView;
@property (nonatomic, strong) NSLayoutConstraint *adBannerHeightConstraint;
@end

@implementation DORenewViewController

- (void)viewDidLoad {
    [super viewDidLoad];
    // Match Dopamine's DONavigationController centered modal card aesthetic natively.
    self.view.backgroundColor = [UIColor colorWithRed:0.06 green:0.10 blue:0.11 alpha:0.88];
    self.view.layer.cornerRadius = 20.0;
    self.view.layer.cornerCurve = kCACornerCurveContinuous;
    self.view.layer.masksToBounds = YES;
    self.view.layer.borderWidth = 1.0;
    self.view.layer.borderColor = [UIColor colorWithWhite:1.0 alpha:0.14].CGColor;

    [self setupLayout];
    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(refreshUI)
                                                 name:DORenewStatusDidChangeNotification
                                               object:nil];
    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(refreshUI)
                                                 name:UIApplicationDidBecomeActiveNotification
                                               object:nil];
}

- (void)viewWillAppear:(BOOL)animated {
    [super viewWillAppear:animated];
    [self.navigationController setNavigationBarHidden:YES animated:NO];
    [DORenewManager sharedManager].presenterViewController = self;
    [self refreshUI];
    [[DORenewManager sharedManager] checkGitHubUpdateForce:NO completion:nil];
    [self.adBannerView resumeRotation];
    [self.adBannerView loadAdsIfNeeded];
}

- (void)viewDidDisappear:(BOOL)animated {
    [super viewDidDisappear:animated];
    [self.adBannerView pauseRotation];
}

- (void)dealloc {
    [[NSNotificationCenter defaultCenter] removeObserver:self];
}

- (UIView *)makeGlassCardWithStack:(UIStackView * __autoreleasing *)outStack {
    UIView *card = [[UIView alloc] init];
    card.translatesAutoresizingMaskIntoConstraints = NO;
    card.backgroundColor = [UIColor colorWithWhite:1.0 alpha:0.07];
    card.layer.cornerRadius = 14.0;
    card.layer.cornerCurve = kCACornerCurveContinuous;
    card.layer.borderWidth = 0.75;
    card.layer.borderColor = [UIColor colorWithWhite:1.0 alpha:0.11].CGColor;

    UIStackView *inner = [[UIStackView alloc] init];
    inner.translatesAutoresizingMaskIntoConstraints = NO;
    inner.axis = UILayoutConstraintAxisVertical;
    inner.spacing = 7;
    [card addSubview:inner];
    [NSLayoutConstraint activateConstraints:@[
        [inner.topAnchor constraintEqualToAnchor:card.topAnchor constant:12],
        [inner.bottomAnchor constraintEqualToAnchor:card.bottomAnchor constant:-12],
        [inner.leadingAnchor constraintEqualToAnchor:card.leadingAnchor constant:12],
        [inner.trailingAnchor constraintEqualToAnchor:card.trailingAnchor constant:-12],
    ]];
    if (outStack) *outStack = inner;
    return card;
}

- (UIButton *)makeButtonWithTitle:(NSString *)title color:(UIColor *)color action:(SEL)sel {
    UIButtonConfiguration *cfg = [UIButtonConfiguration filledButtonConfiguration];
    cfg.title = title;
    cfg.baseBackgroundColor = color;
    cfg.baseForegroundColor = [UIColor whiteColor];
    cfg.cornerStyle = UIButtonConfigurationCornerStyleMedium;
    cfg.contentInsets = NSDirectionalEdgeInsetsMake(8, 12, 8, 12);
    cfg.titleTextAttributesTransformer = ^NSDictionary<NSAttributedStringKey, id> *(NSDictionary<NSAttributedStringKey, id> *incoming) {
        NSMutableDictionary *out = incoming ? [incoming mutableCopy] : [NSMutableDictionary dictionary];
        out[NSFontAttributeName] = [UIFont systemFontOfSize:14 weight:UIFontWeightSemibold];
        return out;
    };

    UIButton *btn = [UIButton buttonWithConfiguration:cfg primaryAction:nil];
    btn.translatesAutoresizingMaskIntoConstraints = NO;
    btn.titleLabel.adjustsFontSizeToFitWidth = YES;
    btn.titleLabel.minimumScaleFactor = 0.85;
    [btn.heightAnchor constraintEqualToConstant:40].active = YES;
    [btn addTarget:self action:sel forControlEvents:UIControlEventTouchUpInside];
    return btn;
}

- (void)setupLayout {
    // Fixed top modal header bar (Title + Close button) so user can always dismiss cleanly.
    UIView *headerBar = [[UIView alloc] init];
    headerBar.translatesAutoresizingMaskIntoConstraints = NO;
    headerBar.backgroundColor = [UIColor colorWithWhite:1.0 alpha:0.05];
    [self.view addSubview:headerBar];

    UILabel *titleLbl = [[UILabel alloc] init];
    titleLbl.translatesAutoresizingMaskIntoConstraints = NO;
    titleLbl.text = [NSString stringWithFormat:@"Tự gia hạn %@", [DORenewManager sharedManager].appDisplayTitle];
    titleLbl.font = [UIFont systemFontOfSize:17 weight:UIFontWeightBold];
    titleLbl.textColor = [UIColor whiteColor];
    [headerBar addSubview:titleLbl];

    UIButton *closeBtn = [UIButton buttonWithType:UIButtonTypeSystem];
    closeBtn.translatesAutoresizingMaskIntoConstraints = NO;
    UIImageSymbolConfiguration *symCfg = [UIImageSymbolConfiguration configurationWithPointSize:20 weight:UIImageSymbolWeightMedium];
    [closeBtn setImage:[UIImage systemImageNamed:@"xmark.circle.fill" withConfiguration:symCfg] forState:UIControlStateNormal];
    closeBtn.tintColor = [UIColor colorWithWhite:1.0 alpha:0.65];
    [closeBtn addTarget:self action:@selector(didTapClose) forControlEvents:UIControlEventTouchUpInside];
    [headerBar addSubview:closeBtn];

    UIView *divider = [[UIView alloc] init];
    divider.translatesAutoresizingMaskIntoConstraints = NO;
    divider.backgroundColor = [UIColor colorWithWhite:1.0 alpha:0.10];
    [headerBar addSubview:divider];

    self.scrollView = [[UIScrollView alloc] init];
    self.scrollView.translatesAutoresizingMaskIntoConstraints = NO;
    self.scrollView.alwaysBounceVertical = YES;
    self.scrollView.showsVerticalScrollIndicator = YES;
    self.scrollView.indicatorStyle = UIScrollViewIndicatorStyleWhite;
    self.scrollView.contentInsetAdjustmentBehavior = UIScrollViewContentInsetAdjustmentNever;
    [self.view addSubview:self.scrollView];

    self.stackView = [[UIStackView alloc] init];
    self.stackView.translatesAutoresizingMaskIntoConstraints = NO;
    self.stackView.axis = UILayoutConstraintAxisVertical;
    self.stackView.spacing = 10;
    [self.scrollView addSubview:self.stackView];

    [NSLayoutConstraint activateConstraints:@[
        [headerBar.topAnchor constraintEqualToAnchor:self.view.topAnchor],
        [headerBar.leadingAnchor constraintEqualToAnchor:self.view.leadingAnchor],
        [headerBar.trailingAnchor constraintEqualToAnchor:self.view.trailingAnchor],
        [headerBar.heightAnchor constraintEqualToConstant:50],

        [titleLbl.leadingAnchor constraintEqualToAnchor:headerBar.leadingAnchor constant:16],
        [titleLbl.centerYAnchor constraintEqualToAnchor:headerBar.centerYAnchor],
        [titleLbl.trailingAnchor constraintLessThanOrEqualToAnchor:closeBtn.leadingAnchor constant:-8],

        [closeBtn.trailingAnchor constraintEqualToAnchor:headerBar.trailingAnchor constant:-12],
        [closeBtn.centerYAnchor constraintEqualToAnchor:headerBar.centerYAnchor],
        [closeBtn.widthAnchor constraintEqualToConstant:34],
        [closeBtn.heightAnchor constraintEqualToConstant:34],

        [divider.leadingAnchor constraintEqualToAnchor:headerBar.leadingAnchor],
        [divider.trailingAnchor constraintEqualToAnchor:headerBar.trailingAnchor],
        [divider.bottomAnchor constraintEqualToAnchor:headerBar.bottomAnchor],
        [divider.heightAnchor constraintEqualToConstant:0.5],

        [self.scrollView.topAnchor constraintEqualToAnchor:headerBar.bottomAnchor],
        [self.scrollView.bottomAnchor constraintEqualToAnchor:self.view.bottomAnchor],
        [self.scrollView.leadingAnchor constraintEqualToAnchor:self.view.leadingAnchor],
        [self.scrollView.trailingAnchor constraintEqualToAnchor:self.view.trailingAnchor],

        [self.stackView.topAnchor constraintEqualToAnchor:self.scrollView.contentLayoutGuide.topAnchor constant:12],
        [self.stackView.bottomAnchor constraintEqualToAnchor:self.scrollView.contentLayoutGuide.bottomAnchor constant:-16],
        [self.stackView.leadingAnchor constraintEqualToAnchor:self.scrollView.contentLayoutGuide.leadingAnchor constant:12],
        [self.stackView.trailingAnchor constraintEqualToAnchor:self.scrollView.contentLayoutGuide.trailingAnchor constant:-12],
        [self.stackView.widthAnchor constraintEqualToAnchor:self.scrollView.frameLayoutGuide.widthAnchor constant:-24],
    ]];

    // 1. Certificate / Profile Status Card
    UIStackView *statusInner = nil;
    UIView *statusCard = [self makeGlassCardWithStack:&statusInner];
    self.expiryHeadlineLabel = [[UILabel alloc] init];
    self.expiryHeadlineLabel.font = [UIFont systemFontOfSize:19 weight:UIFontWeightBold];
    self.expiryHeadlineLabel.textColor = [UIColor whiteColor];
    self.expiryHeadlineLabel.numberOfLines = 0;

    self.identityDetailLabel = [[UILabel alloc] init];
    self.identityDetailLabel.font = [UIFont systemFontOfSize:12.5];
    self.identityDetailLabel.textColor = [UIColor colorWithWhite:1.0 alpha:0.75];
    self.identityDetailLabel.numberOfLines = 0;

    [statusInner addArrangedSubview:self.expiryHeadlineLabel];
    [statusInner addArrangedSubview:self.identityDetailLabel];
    [self.stackView addArrangedSubview:statusCard];

    // 2. Renew Actions & Progress Card (placed right under status for 1-tap access!)
    UIStackView *actionInner = nil;
    UIView *actionCard = [self makeGlassCardWithStack:&actionInner];
    self.progressLabel = [[UILabel alloc] init];
    self.progressLabel.font = [UIFont systemFontOfSize:12.5];
    self.progressLabel.textColor = [UIColor colorWithWhite:1.0 alpha:0.85];
    self.progressLabel.numberOfLines = 0;

    self.progressBar = [[UIProgressView alloc] initWithProgressViewStyle:UIProgressViewStyleDefault];
    self.progressBar.progressTintColor = [UIColor colorWithRed:0.18 green:0.78 blue:0.52 alpha:1.0];
    self.progressBar.trackTintColor = [UIColor colorWithWhite:1.0 alpha:0.15];

    self.renewNowButton = [self makeButtonWithTitle:@"Gia hạn ngay (+7 ngày)"
                                              color:[UIColor colorWithRed:0.13 green:0.65 blue:0.45 alpha:1.0]
                                             action:@selector(didTapRenewNow)];
    self.fullResignButton = [self makeButtonWithTitle:@"Ký lại & cài đè đầy đủ (Full Re-sign)"
                                                color:[UIColor colorWithWhite:1.0 alpha:0.13]
                                               action:@selector(didTapFullResign)];
    [actionInner addArrangedSubview:self.progressLabel];
    [actionInner addArrangedSubview:self.progressBar];
    [actionInner addArrangedSubview:self.renewNowButton];
    [actionInner addArrangedSubview:self.fullResignButton];
    [self.stackView addArrangedSubview:actionCard];

    // 3. VPN & Pairing Card
    UIStackView *vpnInner = nil;
    UIView *vpnCard = [self makeGlassCardWithStack:&vpnInner];
    self.vpnStatusLabel = [[UILabel alloc] init];
    self.vpnStatusLabel.font = [UIFont systemFontOfSize:13.5 weight:UIFontWeightSemibold];
    self.vpnStatusLabel.textColor = [UIColor whiteColor];
    self.vpnStatusLabel.numberOfLines = 0;

    self.wgReflectorLabel = [[UILabel alloc] init];
    self.wgReflectorLabel.font = [UIFont systemFontOfSize:12.0];
    self.wgReflectorLabel.textColor = [UIColor colorWithWhite:1.0 alpha:0.78];
    self.wgReflectorLabel.numberOfLines = 0;

    self.pairingStatusLabel = [[UILabel alloc] init];
    self.pairingStatusLabel.font = [UIFont systemFontOfSize:12.5];
    self.pairingStatusLabel.textColor = [UIColor colorWithWhite:1.0 alpha:0.72];
    self.pairingStatusLabel.numberOfLines = 0;

    self.vpnButton = [self makeButtonWithTitle:@"Bật LocalDevVPN / WireGuard"
                                         color:[UIColor colorWithRed:0.15 green:0.46 blue:0.86 alpha:1.0]
                                        action:@selector(didTapVPNButton)];
    UIButton *hotspotBtn = [self makeButtonWithTitle:@"Bật Điểm truy cập cá nhân (0 Wi-Fi / 0 VPN)"
                                               color:[UIColor colorWithRed:0.12 green:0.56 blue:0.46 alpha:1.0]
                                              action:@selector(didTapHotspotButton)];
    self.wgExportButton = [self makeButtonWithTitle:@"Xuất Loopback.conf vào WireGuard (0 cần VPS)"
                                              color:[UIColor colorWithRed:0.35 green:0.44 blue:0.82 alpha:1.0]
                                             action:@selector(didTapWireGuardExport)];
    UIButton *probeBtn = [self makeButtonWithTitle:@"Kiểm tra kết nối (0 VPN / 10.7.0.1)"
                                             color:[UIColor colorWithWhite:1.0 alpha:0.13]
                                            action:@selector(didTapProbe)];
    UIButton *importPairBtn = [self makeButtonWithTitle:@"Nhập file ghép nối (pairing.plist)"
                                                  color:[UIColor colorWithWhite:1.0 alpha:0.10]
                                                 action:@selector(didTapImportPairing)];
    UIButton *aShellBtn = [self makeButtonWithTitle:@"Cài không cần PC qua a-Shell mini (iOS 27+)"
                                              color:[UIColor colorWithWhite:1.0 alpha:0.09]
                                             action:@selector(didTapAShellGuide)];
    [vpnInner addArrangedSubview:self.vpnStatusLabel];
    [vpnInner addArrangedSubview:self.wgReflectorLabel];
    [vpnInner addArrangedSubview:self.pairingStatusLabel];
    [vpnInner addArrangedSubview:hotspotBtn];
    [vpnInner addArrangedSubview:self.vpnButton];
    [vpnInner addArrangedSubview:self.wgExportButton];
    [vpnInner addArrangedSubview:probeBtn];
    [vpnInner addArrangedSubview:importPairBtn];
    [vpnInner addArrangedSubview:aShellBtn];
    [self.stackView addArrangedSubview:vpnCard];

    // 4. Daily Automation & Apple ID Card
    UIStackView *cfgInner = nil;
    UIView *cfgCard = [self makeGlassCardWithStack:&cfgInner];

    UIStackView *switchRow = [[UIStackView alloc] init];
    switchRow.axis = UILayoutConstraintAxisHorizontal;
    switchRow.alignment = UIStackViewAlignmentCenter;
    switchRow.spacing = 8;
    UILabel *dailyLbl = [[UILabel alloc] init];
    dailyLbl.text = @"Tự gia hạn hàng ngày (24h)";
    dailyLbl.font = [UIFont systemFontOfSize:14 weight:UIFontWeightSemibold];
    dailyLbl.textColor = [UIColor whiteColor];
    self.dailySwitch = [[UISwitch alloc] init];
    self.dailySwitch.onTintColor = [UIColor colorWithRed:0.13 green:0.65 blue:0.45 alpha:1.0];
    [self.dailySwitch addTarget:self action:@selector(didToggleDailySwitch:) forControlEvents:UIControlEventValueChanged];
    [switchRow addArrangedSubview:dailyLbl];
    [switchRow addArrangedSubview:self.dailySwitch];

    self.appleIDLabel = [[UILabel alloc] init];
    self.appleIDLabel.font = [UIFont systemFontOfSize:12.5];
    self.appleIDLabel.textColor = [UIColor colorWithWhite:1.0 alpha:0.75];
    self.appleIDLabel.numberOfLines = 0;

    UIButton *acctBtn = [self makeButtonWithTitle:@"Đăng nhập / Đổi Apple ID ký"
                                            color:[UIColor colorWithWhite:1.0 alpha:0.13]
                                           action:@selector(didTapAppleID)];
    UIButton *shortcutBtn = [self makeButtonWithTitle:@"Hướng dẫn Tự động hóa hàng ngày (Phím tắt)"
                                                color:[UIColor colorWithWhite:1.0 alpha:0.11]
                                               action:@selector(didTapShortcutsGuide)];
    UIButton *logBtn = [self makeButtonWithTitle:@"Xem nhật ký gia hạn"
                                           color:[UIColor colorWithWhite:1.0 alpha:0.09]
                                          action:@selector(didTapViewLogs)];

    [cfgInner addArrangedSubview:switchRow];
    [cfgInner addArrangedSubview:self.appleIDLabel];
    [cfgInner addArrangedSubview:acctBtn];
    [cfgInner addArrangedSubview:shortcutBtn];
    [cfgInner addArrangedSubview:logBtn];
    [self.stackView addArrangedSubview:cfgCard];

    // 5. GitHub Self-Update Card
    UIStackView *updInner = nil;
    UIView *updCard = [self makeGlassCardWithStack:&updInner];
    UILabel *updHeader = [[UILabel alloc] init];
    updHeader.text = @"Cập nhật trực tiếp từ GitHub";
    updHeader.font = [UIFont systemFontOfSize:14 weight:UIFontWeightSemibold];
    updHeader.textColor = [UIColor whiteColor];

    self.updateStatusLabel = [[UILabel alloc] init];
    self.updateStatusLabel.font = [UIFont systemFontOfSize:12.5];
    self.updateStatusLabel.textColor = [UIColor colorWithWhite:1.0 alpha:0.78];
    self.updateStatusLabel.numberOfLines = 0;

    self.installUpdateButton = [self makeButtonWithTitle:@"Tải, ký & nâng cấp bản mới"
                                                   color:[UIColor colorWithRed:0.16 green:0.54 blue:0.96 alpha:1.0]
                                                  action:@selector(didTapInstallUpdate)];
    self.installUpdateButton.hidden = YES;

    self.checkUpdateButton = [self makeButtonWithTitle:@"Kiểm tra bản mới trên GitHub"
                                                 color:[UIColor colorWithWhite:1.0 alpha:0.12]
                                                action:@selector(didTapCheckUpdate)];

    [updInner addArrangedSubview:updHeader];
    [updInner addArrangedSubview:self.updateStatusLabel];
    [updInner addArrangedSubview:self.installUpdateButton];
    [updInner addArrangedSubview:self.checkUpdateButton];
    [self.stackView addArrangedSubview:updCard];

    // 6. Remote Cloudflare Ad Banner (scrolls naturally inside stack, never covers any button)
    self.adBannerView = [[DOAdBannerView alloc] initWithFrame:CGRectZero];
    self.adBannerHeightConstraint = [self.adBannerView.heightAnchor constraintEqualToConstant:0.0];
    self.adBannerHeightConstraint.active = YES;
    [self.stackView addArrangedSubview:self.adBannerView];

    __weak typeof(self) weakSelf = self;
    self.adBannerView.onVisibilityChanged = ^(BOOL hasVisibleAd) {
        __strong typeof(weakSelf) strongSelf = weakSelf;
        if (!strongSelf) return;
        CGFloat w = strongSelf.stackView.bounds.size.width;
        if (w <= 0) w = MAX(260.0, strongSelf.view.bounds.size.width - 28.0);
        strongSelf.adBannerHeightConstraint.constant = hasVisibleAd ? [DOAdBannerView recommendedHeightForWidth:w] : 0.0;
        [UIView animateWithDuration:0.25 animations:^{
            [strongSelf.view layoutIfNeeded];
        }];
    };
    [self.adBannerView loadAdsIfNeeded];
}

- (void)didTapClose {
    [self.navigationController popViewControllerAnimated:YES];
}

- (void)refreshUI {
    if (![NSThread isMainThread]) {
        dispatch_async(dispatch_get_main_queue(), ^{
            [self refreshUI];
        });
        return;
    }
    DORenewManager *mgr = [DORenewManager sharedManager];
    DORenewProfileStatus *st = [mgr currentProfileStatus];

    if (st.isTrollStore) {
        self.expiryHeadlineLabel.text = @"TrollStore · Vĩnh viễn (Không hết hạn)";
        self.expiryHeadlineLabel.textColor = [UIColor colorWithRed:0.30 green:0.88 blue:0.56 alpha:1.0];
    } else if (st.hasProfile) {
        int days = (int)floor(st.remainingDays);
        int hours = (int)floor((st.remainingDays - days) * 24.0);
        if (st.isExpired) {
            self.expiryHeadlineLabel.text = @"Chứng chỉ đã hết hạn · Cần gia hạn";
            self.expiryHeadlineLabel.textColor = [UIColor systemRedColor];
        } else {
            self.expiryHeadlineLabel.text = [NSString stringWithFormat:@"Còn %d ngày %d giờ", days, hours];
            self.expiryHeadlineLabel.textColor = (st.remainingDays < 2.0)
                ? [UIColor systemOrangeColor]
                : [UIColor colorWithRed:0.30 green:0.88 blue:0.56 alpha:1.0];
        }
    } else {
        self.expiryHeadlineLabel.text = @"Bản chưa nhúng profile (Ad-Hoc / Debug)";
        self.expiryHeadlineLabel.textColor = [UIColor systemYellowColor];
    }

    NSString *lastRenewLine = @"Lần gia hạn gần nhất: chưa có";
    if (mgr.lastRenewedUnix > 0) {
        NSDateFormatter *df = [[NSDateFormatter alloc] init];
        df.dateFormat = @"HH:mm dd/MM/yyyy";
        NSString *ts = [df stringFromDate:[NSDate dateWithTimeIntervalSince1970:(NSTimeInterval)mgr.lastRenewedUnix]];
        lastRenewLine = [NSString stringWithFormat:@"Gia hạn gần nhất: %@ (%@)",
                         ts, mgr.lastRenewWasFast ? @"nhanh misagent" : @"ký lại đầy đủ"];
    }
    NSString *embLine = @"";
    if (!st.isTrollStore && st.embeddedExpiresUnix > 0) {
        int eDays = (int)floor(st.embeddedRemainingDays);
        int eHours = (int)floor((st.embeddedRemainingDays - eDays) * 24.0);
        embLine = [NSString stringWithFormat:@"\nHạn gốc trong .app (embedded): %d ngày %d giờ (tự ký đầy đủ khi ≤ 3 ngày)", eDays, eHours];
    }
    self.identityDetailLabel.text = [NSString stringWithFormat:@"Bundle ID: %@\nTeam ID: %@\n%@%@",
                                     st.bundleID.length > 0 ? st.bundleID : @"?",
                                     st.teamID.length > 0 ? st.teamID : @"(trống)",
                                     lastRenewLine,
                                     embLine];

    BOOL directUp = [mgr isDirectLocalReachable];
    BOOL vpnUp = directUp || [mgr isLoopbackVPNActive];
    BOOL hasLocalDev = [mgr isLocalDevVPNInstalled];
    BOOL hasWireGuard = [mgr isWireGuardInstalled];
    (void)hasWireGuard;
    self.vpnStatusLabel.text = directUp
        ? @"Trực tiếp (Wi-Fi / Hotspot · 0 VPN): SẴN SÀNG ✓"
        : (vpnUp
            ? [NSString stringWithFormat:@"%@ (10.7.0.1): ĐANG BẬT ✓", mgr.activeLoopbackProviderName]
            : @"Chưa có Wi-Fi/Hotspot 0-VPN & VPN 10.7.0.1 đang tắt");
    self.vpnStatusLabel.textColor = vpnUp
        ? [UIColor colorWithRed:0.30 green:0.88 blue:0.56 alpha:1.0]
        : [UIColor systemOrangeColor];
    if (mgr.wgReflectorBound) {
        self.wgReflectorLabel.text = @"WireGuard cục bộ (127.0.0.1:51820): Đang sẵn sàng · 0 cần VPS";
        self.wgReflectorLabel.textColor = [UIColor colorWithRed:0.35 green:0.88 blue:0.62 alpha:1.0];
    } else if (mgr.wgReflectorError.length > 0) {
        self.wgReflectorLabel.text = [NSString stringWithFormat:@"WireGuard cục bộ: %@", mgr.wgReflectorError];
        self.wgReflectorLabel.textColor = [UIColor systemOrangeColor];
    } else {
        self.wgReflectorLabel.text = @"WireGuard cục bộ (127.0.0.1:51820): Đang khởi tạo…";
        self.wgReflectorLabel.textColor = [UIColor colorWithWhite:1.0 alpha:0.70];
    }
    self.pairingStatusLabel.text = [NSString stringWithFormat:@"Ghép nối: %@", mgr.pairingModeLabel];

    NSString *vpnTitle = nil;
    if (hasLocalDev) {
        vpnTitle = vpnUp ? @"Mở lại LocalDevVPN" : @"Bật LocalDevVPN (10.7.0.1)";
    } else {
        vpnTitle = vpnUp ? @"VPN WireGuard đã bật ✓ (10.7.0.1)" : @"Thiết lập & Bật WireGuard (10.7.0.1)";
    }
    UIButtonConfiguration *vpnCfg = [self.vpnButton.configuration copy];
    vpnCfg.title = vpnTitle;
    self.vpnButton.configuration = vpnCfg;

    UIButtonConfiguration *wgCfg = [self.wgExportButton.configuration copy];
    wgCfg.title = @"Xuất & Thiết lập Loopback.conf cho WireGuard (0 cần VPS)";
    self.wgExportButton.configuration = wgCfg;

    self.dailySwitch.on = mgr.dailyAutoRenewEnabled;
    if (mgr.savedAppleID.length > 0 && mgr.hasSavedPassword) {
        self.appleIDLabel.text = [NSString stringWithFormat:@"Apple ID: %@ (đã lưu Keychain riêng)", mgr.savedAppleID];
    } else if (mgr.savedAppleID.length > 0) {
        self.appleIDLabel.text = [NSString stringWithFormat:@"Apple ID: %@ (chưa lưu mật khẩu — bấm để nhập)", mgr.savedAppleID];
    } else {
        self.appleIDLabel.text = @"Apple ID: Chưa đăng nhập (dùng đúng Apple ID đã cài qua USB)";
    }

    self.progressBar.hidden = !mgr.isBusy;
    self.progressBar.progress = (float)mgr.progressFraction;
    if (mgr.isBusy) {
        self.progressLabel.text = mgr.progressStage.length > 0 ? mgr.progressStage : @"Đang xử lý…";
        UIButtonConfiguration *rCfg = [self.renewNowButton.configuration copy];
        rCfg.title = @"Hủy đang gia hạn";
        rCfg.baseBackgroundColor = [UIColor systemRedColor];
        self.renewNowButton.configuration = rCfg;
        self.fullResignButton.enabled = NO;
    } else {
        self.progressLabel.text = mgr.lastError.length > 0
            ? [NSString stringWithFormat:@"Lỗi gần nhất: %@", mgr.lastError]
            : (mgr.lastSuccessSummary ?: @"Sẵn sàng gia hạn nhanh (~2 giây) hoặc ký lại đầy đủ qua LocalDevVPN / WireGuard.");
        UIButtonConfiguration *rCfg = [self.renewNowButton.configuration copy];
        rCfg.title = @"Gia hạn ngay (+7 ngày)";
        rCfg.baseBackgroundColor = [UIColor colorWithRed:0.13 green:0.65 blue:0.45 alpha:1.0];
        self.renewNowButton.configuration = rCfg;
        self.fullResignButton.enabled = YES;
    }

    // Update GitHub Self-Update card
    DOGitHubUpdateInfo *upd = mgr.latestUpdateInfo;
    if (mgr.isCheckingUpdate) {
        self.updateStatusLabel.text = [NSString stringWithFormat:@"Bản đang cài: %@ · Đang kiểm tra GitHub…", mgr.currentReleaseTag];
        self.checkUpdateButton.enabled = NO;
        self.installUpdateButton.hidden = YES;
    } else if (upd && upd.isNewer) {
        double mb = (double)upd.assetSizeBytes / (1024.0 * 1024.0);
        self.updateStatusLabel.text = [NSString stringWithFormat:@"Có bản mới: %@ (đang dùng %@) · %@ (%.1f MB)\nTự kiểm tra SHA-256, ký bằng Apple ID và nâng cấp giữ nguyên dữ liệu.",
                                       upd.latestTag, upd.currentTag, upd.assetName, mb];
        self.updateStatusLabel.textColor = [UIColor colorWithRed:0.35 green:0.88 blue:0.62 alpha:1.0];
        UIButtonConfiguration *iCfg = [self.installUpdateButton.configuration copy];
        iCfg.title = upd.isTrollStoreAsset
            ? [NSString stringWithFormat:@"Cài %@ qua TrollStore", upd.latestTag]
            : [NSString stringWithFormat:@"Tải, ký & nâng cấp lên %@", upd.latestTag];
        self.installUpdateButton.configuration = iCfg;
        self.installUpdateButton.hidden = NO;
        self.installUpdateButton.enabled = !mgr.isBusy;
        self.checkUpdateButton.enabled = !mgr.isBusy;
    } else if (upd) {
        self.updateStatusLabel.text = [NSString stringWithFormat:@"Đang ở bản mới nhất: %@ (GitHub: %@)", mgr.currentReleaseTag, upd.latestTag];
        self.updateStatusLabel.textColor = [UIColor colorWithWhite:1.0 alpha:0.75];
        self.installUpdateButton.hidden = YES;
        self.checkUpdateButton.enabled = !mgr.isBusy;
    } else {
        self.updateStatusLabel.text = [NSString stringWithFormat:@"Bản đang cài: %@ (%@)\nNguồn: github.com/hongson117/Dopamine-S",
                                       mgr.currentReleaseTag, mgr.isRootHideVariant ? @"RootHide" : @"Rootless"];
        self.updateStatusLabel.textColor = [UIColor colorWithWhite:1.0 alpha:0.75];
        self.installUpdateButton.hidden = YES;
        self.checkUpdateButton.enabled = !mgr.isBusy;
    }
}

#pragma mark - Actions

- (void)didTapHotspotButton {
    [[DORenewManager sharedManager] openHotspotSettingsAndPendingRenew:YES];
}

- (void)didTapVPNButton {
    DORenewManager *mgr = [DORenewManager sharedManager];
    if ([mgr isLocalDevVPNInstalled]) {
        [mgr openLocalDevVPNOrStoreAndPendingRenew:NO];
    } else {
        [self didTapWireGuardExport];
    }
}

- (void)didTapWireGuardExport {
    DORenewManager *mgr = [DORenewManager sharedManager];
    NSString *msg =
        @"Thiết lập WireGuard Loopback cục bộ (127.0.0.1:51820 · 0 cần VPS):\n\n"
        @"1. Nếu chưa có WireGuard, bấm \"Tải WireGuard (App Store)\" bên dưới (miễn phí, iOS 15+).\n"
        @"2. Bấm \"Xuất / Lưu Loopback.conf\" → chọn biểu tượng WireGuard (hoặc Lưu vào Tệp rồi mở WireGuard → dấu + → Tạo từ tệp).\n"
        @"3. Bật công tắc Loopback trong WireGuard rồi quay lại đây bấm \"Kiểm tra kết nối 10.7.0.1\".\n"
        @"(Lưu ý: nếu máy có SideStore chạy nền, vuốt đóng SideStore trước để nhả cổng 51820.)";
    UIAlertController *ac = [UIAlertController alertControllerWithTitle:@"Thiết lập WireGuard (0 cần VPS)"
                                                                message:msg
                                                         preferredStyle:UIAlertControllerStyleActionSheet];
    [ac addAction:[UIAlertAction actionWithTitle:@"Xuất / Chia sẻ Loopback.conf sang WireGuard" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a) {
        NSURL *fileURL = [mgr wireGuardLoopbackConfigFileURL];
        UIActivityViewController *avc = [[UIActivityViewController alloc] initWithActivityItems:@[fileURL] applicationActivities:nil];
        avc.popoverPresentationController.sourceView = self.wgExportButton;
        avc.popoverPresentationController.sourceRect = self.wgExportButton.bounds;
        [self presentViewController:avc animated:YES completion:nil];
    }]];
    [ac addAction:[UIAlertAction actionWithTitle:@"Sao chép nội dung Loopback.conf" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a) {
        NSString *text = [NSString stringWithContentsOfURL:[mgr wireGuardLoopbackConfigFileURL] encoding:NSUTF8StringEncoding error:nil] ?: @"";
        [UIPasteboard generalPasteboard].string = text;
        self.progressLabel.text = @"Đã sao chép nội dung Loopback.conf vào bộ nhớ tạm.";
    }]];
    [ac addAction:[UIAlertAction actionWithTitle:@"Tải WireGuard trên App Store (Miễn phí)" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a) {
        [mgr openWireGuardStore];
    }]];
    [ac addAction:[UIAlertAction actionWithTitle:@"Đóng" style:UIAlertActionStyleCancel handler:nil]];
    ac.popoverPresentationController.sourceView = self.wgExportButton;
    ac.popoverPresentationController.sourceRect = self.wgExportButton.bounds;
    [self presentViewController:ac animated:YES completion:nil];
}

- (void)didTapAShellGuide {
    DORenewManager *mgr = [DORenewManager sharedManager];
    NSString *cmd = @"curl -fsSL https://raw.githubusercontent.com/FrizzleM/siboot/main/ashell/install.sh | sh";
    NSString *ipaURL = [mgr latestVariantIPAURLString];
    NSString *msg = [NSString stringWithFormat:
        @"Cài %@ trực tiếp trên iOS 27+ không cần PC (thay Open Minis đã bị gỡ):\n\n"
        @"1. Tải miễn phí \"a-Shell mini\" và \"WireGuard\" từ App Store.\n"
        @"2. Mở a-Shell mini, dán lệnh:\n%@\n"
        @"3. Chọn Install → Any IPA / Link và dán link IPA chính thức:\n%@\n\n"
        @"(Với iOS 15–26: cài lần đầu qua bộ cài USB Windows/Mac/Linux rồi tự gia hạn trên máy bằng WireGuard cục bộ 127.0.0.1:51820 hoặc LocalDevVPN.)",
        mgr.appDisplayTitle, cmd, ipaURL];
    UIAlertController *ac = [UIAlertController alertControllerWithTitle:@"Cài qua a-Shell mini (iOS 27+)"
                                                                message:msg
                                                         preferredStyle:UIAlertControllerStyleAlert];
    [ac addAction:[UIAlertAction actionWithTitle:@"Sao chép lệnh a-Shell mini" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a) {
        [UIPasteboard generalPasteboard].string = cmd;
        self.progressLabel.text = @"Đã sao chép lệnh a-Shell mini.";
    }]];
    [ac addAction:[UIAlertAction actionWithTitle:@"Sao chép link IPA" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a) {
        [UIPasteboard generalPasteboard].string = ipaURL;
        self.progressLabel.text = @"Đã sao chép link IPA mới nhất.";
    }]];
    [ac addAction:[UIAlertAction actionWithTitle:@"Tải a-Shell mini (App Store)" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a) {
        [mgr openAShellMiniStore];
    }]];
    [ac addAction:[UIAlertAction actionWithTitle:@"Đóng" style:UIAlertActionStyleCancel handler:nil]];
    [self presentViewController:ac animated:YES completion:nil];
}

- (void)didTapProbe {
    self.progressLabel.text = @"Đang kiểm tra 10.7.0.1…";
    [[DORenewManager sharedManager] probeDeviceWithCompletion:^(BOOL ok, NSString *message) {
        [self showAlertTitle:ok ? @"Kết nối thành công" : @"Chưa kết nối được" message:message];
        [self refreshUI];
    }];
}

- (void)didTapImportPairing {
    UIDocumentPickerViewController *picker = [[UIDocumentPickerViewController alloc]
        initForOpeningContentTypes:@[UTTypeItem]
                              asCopy:NO];
    picker.delegate = self;
    picker.allowsMultipleSelection = NO;
    [self presentViewController:picker animated:YES completion:nil];
}

- (void)documentPicker:(UIDocumentPickerViewController *)controller didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
    NSURL *url = urls.firstObject;
    if (!url) return;
    NSString *errMsg = nil;
    BOOL ok = [[DORenewManager sharedManager] importPairingFileFromURL:url errorMessage:&errMsg];
    [self refreshUI];
    [self showAlertTitle:ok ? @"Đã nhập file ghép nối" : @"File ghép nối không hợp lệ"
                 message:ok ? @"Đã lưu file ghép nối vào vùng bảo mật riêng. Bây giờ bạn có thể bật LocalDevVPN và bấm Gia hạn ngay (+7 ngày)." : (errMsg ?: @"Không đọc được file ghép nối.")];
}

- (void)didTapRenewNow {
    DORenewManager *mgr = [DORenewManager sharedManager];
    if (mgr.isBusy) {
        [mgr cancelCurrentOperation];
        return;
    }
    if (![mgr isLoopbackVPNActive]) {
        [mgr openLocalDevVPNOrStoreAndPendingRenew:YES];
        return;
    }
    [mgr renewNowInteractive:YES forceFullReinstall:NO completion:^(BOOL ok, NSString *message) {
        [self showAlertTitle:ok ? @"Gia hạn thành công" : @"Gia hạn chưa hoàn tất" message:message];
        [self refreshUI];
    }];
}

- (void)didTapFullResign {
    DORenewManager *mgr = [DORenewManager sharedManager];
    if (mgr.isBusy) return;
    if (![mgr isLoopbackVPNActive]) {
        [mgr openLocalDevVPNOrStoreAndPendingRenew:YES];
        return;
    }
    [mgr renewNowInteractive:YES forceFullReinstall:YES completion:^(BOOL ok, NSString *message) {
        [self showAlertTitle:ok ? @"Ký lại đầy đủ thành công" : @"Ký lại thất bại" message:message];
        [self refreshUI];
    }];
}

- (void)didToggleDailySwitch:(UISwitch *)sender {
    [DORenewManager sharedManager].dailyAutoRenewEnabled = sender.isOn;
}

- (void)didTapCheckUpdate {
    DORenewManager *mgr = [DORenewManager sharedManager];
    [mgr checkGitHubUpdateForce:YES completion:^(DOGitHubUpdateInfo * _Nullable info, NSString * _Nullable errorMessage) {
        [self refreshUI];
        if (errorMessage.length > 0) {
            [self showAlertTitle:@"Không kiểm tra được GitHub" message:errorMessage];
        } else if (info && info.isNewer) {
            [self showAlertTitle:[NSString stringWithFormat:@"Có bản mới %@", info.latestTag]
                         message:[NSString stringWithFormat:@"Phát hiện bản %@ (%@). Bấm nút xanh \"Tải, ký & nâng cấp\" để cập nhật ngay trên máy.", info.latestTag, info.assetName]];
        } else if (info) {
            [self showAlertTitle:@"Đã là bản mới nhất"
                         message:[NSString stringWithFormat:@"Bạn đang dùng %@ (mới nhất trên GitHub: %@).", info.currentTag, info.latestTag]];
        }
    }];
}

- (void)didTapInstallUpdate {
    DORenewManager *mgr = [DORenewManager sharedManager];
    DOGitHubUpdateInfo *info = mgr.latestUpdateInfo;
    if (!info || mgr.isBusy) return;
    [mgr installGitHubUpdate:info completion:^(BOOL ok, NSString *message) {
        [self showAlertTitle:ok ? @"Nâng cấp hoàn tất" : @"Nâng cấp chưa hoàn tất" message:message];
        [self refreshUI];
    }];
}

- (void)didTapAppleID {
    DORenewManager *mgr = [DORenewManager sharedManager];
    UIAlertController *ac = [UIAlertController alertControllerWithTitle:@"Apple ID gia hạn Dopamine-S"
                                                                message:@"Nhập đúng Apple ID đã dùng trong bộ cài USB (lưu trong Keychain riêng của Dopamine-S)."
                                                         preferredStyle:UIAlertControllerStyleAlert];
    [ac addTextFieldWithConfigurationHandler:^(UITextField *tf) {
        tf.placeholder = @"email@icloud.com";
        tf.keyboardType = UIKeyboardTypeEmailAddress;
        tf.autocapitalizationType = UITextAutocapitalizationTypeNone;
        tf.text = mgr.savedAppleID ?: @"";
    }];
    [ac addTextFieldWithConfigurationHandler:^(UITextField *tf) {
        tf.placeholder = @"Mật khẩu Apple ID";
        tf.secureTextEntry = YES;
    }];
    [ac addAction:[UIAlertAction actionWithTitle:@"Xóa tài khoản" style:UIAlertActionStyleDestructive handler:^(UIAlertAction *a) {
        [mgr clearSavedCredentials];
        [self refreshUI];
    }]];
    [ac addAction:[UIAlertAction actionWithTitle:@"Hủy" style:UIAlertActionStyleCancel handler:nil]];
    [ac addAction:[UIAlertAction actionWithTitle:@"Lưu" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a) {
        NSString *email = ac.textFields[0].text ?: @"";
        NSString *pw = ac.textFields[1].text ?: @"";
        if (email.length > 0 && pw.length > 0) {
            [mgr saveAppleID:email password:pw];
            [self refreshUI];
        }
    }]];
    [self presentViewController:ac animated:YES completion:nil];
}

- (void)didTapShortcutsGuide {
    DORenewManager *mgr = [DORenewManager sharedManager];
    NSString *scheme = mgr.urlScheme;
    NSString *guide = [NSString stringWithFormat:
        @"Hướng dẫn tự gia hạn hàng ngày (iOS 15–26) KHÔNG CẦN VPN · KHÔNG CẦN WI-FI (ưu tiên trực tiếp qua lo0, dự phòng WireGuard):\n\n"
        @"Cách 1 (0 VPN khi có Wi-Fi): Chỉ cần máy đang kết nối Wi-Fi và mở %@ → app tự ký trực tiếp không cần bật VPN.\n\n"
        @"Cách 2 (0 VPN · 0 Wi-Fi chỉ dùng 4G/5G qua Phím tắt · 100%% rảnh tay):\n"
        @"1. Mở Phím tắt → Tự động hóa → (+) → Thời gian trong ngày (chọn \"Chạy ngay lập tức\").\n"
        @"2. Thêm tác vụ \"Đặt Điểm truy cập cá nhân\" → Bật (không cần thiết bị khác kết nối).\n"
        @"3. Chờ 2 giây → thêm Mở URL: %@://refresh\n"
        @"4. Chờ 10 giây → \"Đặt Điểm truy cập cá nhân\" → Tắt.\n\n"
        @"Cách 3 (Dự phòng WireGuard 127.0.0.1:51820 · 0 cần VPS): Xuất Loopback.conf sang WireGuard, rồi dùng tác vụ \"Đặt VPN\" → WireGuard Loopback trong Phím tắt.",
        mgr.appDisplayTitle, scheme];
    [self showAlertTitle:@"Tự động hóa hàng ngày" message:guide];
}

- (void)didTapViewLogs {
    NSString *logs = [[DORenewManager sharedManager] readDiagnosticLog];
    UIAlertController *ac = [UIAlertController alertControllerWithTitle:@"Nhật ký gia hạn"
                                                                message:logs
                                                         preferredStyle:UIAlertControllerStyleAlert];
    [ac addAction:[UIAlertAction actionWithTitle:@"Sao chép" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a) {
        [UIPasteboard generalPasteboard].string = logs;
    }]];
    [ac addAction:[UIAlertAction actionWithTitle:@"Đóng" style:UIAlertActionStyleCancel handler:nil]];
    [self presentViewController:ac animated:YES completion:nil];
}

- (void)showAlertTitle:(NSString *)title message:(NSString *)message {
    UIAlertController *ac = [UIAlertController alertControllerWithTitle:title
                                                                message:message
                                                         preferredStyle:UIAlertControllerStyleAlert];
    [ac addAction:[UIAlertAction actionWithTitle:@"OK" style:UIAlertActionStyleDefault handler:nil]];
    [self presentViewController:ac animated:YES completion:nil];
}

@end
