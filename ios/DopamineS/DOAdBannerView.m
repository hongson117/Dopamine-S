#import "DOAdBannerView.h"

static NSString * const kDODefaultAdsConfigURL = @"https://torrplayer-ads.liensonoptic-vn.workers.dev/config.json";
static NSString * const kDOAdsUserAgent = @"Mozilla/5.0 (iPhone; CPU iPhone OS 16_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/16.6 Mobile/15E148 Safari/604.1";
static const CGFloat kDOHeroAspectRatio = 1920.0 / 420.0; // ~4.5714 (matches HERO_SLIDE 1920x420)
static const NSTimeInterval kDODefaultRotateInterval = 5.0;
static const NSTimeInterval kDOConfigRefreshTTL = 300.0; // 5 minutes

@interface DORemoteAdItem : NSObject
@property (nonatomic, copy) NSString *itemID;
@property (nonatomic, copy) NSString *imageURL;
@property (nonatomic, copy) NSString *title;
@property (nonatomic, copy) NSString *subtitle;
@property (nonatomic, copy) NSString *targetURL;
@property (nonatomic, copy) NSString *qrLabel;
@property (nonatomic, strong, nullable) UIImage *decodedImage;
@end

@implementation DORemoteAdItem
@end

#pragma mark - Shared Ad Config & Image Store

@interface DORemoteAdsStore : NSObject
+ (instancetype)sharedStore;
- (void)fetchAdsWithCompletion:(void (^)(NSArray<DORemoteAdItem *> *slides, NSTimeInterval minDisplaySec))completion;
- (void)loadImageForItem:(DORemoteAdItem *)item completion:(void (^)(UIImage * _Nullable image))completion;
@end

@interface DORemoteAdsStore ()
@property (nonatomic, strong) NSURLSession *session;
@property (nonatomic, strong) NSCache<NSString *, UIImage *> *imageCache;
@property (nonatomic, strong, nullable) NSArray<DORemoteAdItem *> *cachedSlides;
@property (nonatomic, assign) NSTimeInterval cachedMinDisplaySec;
@property (nonatomic, assign) NSTimeInterval lastFetchUnix;
@property (nonatomic, assign) BOOL fetchInFlight;
@property (nonatomic, strong) NSMutableArray<void (^)(NSArray<DORemoteAdItem *> *, NSTimeInterval)> *pendingCallbacks;
@end

@implementation DORemoteAdsStore

+ (instancetype)sharedStore {
    static DORemoteAdsStore *inst = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        inst = [[DORemoteAdsStore alloc] init];
    });
    return inst;
}

- (instancetype)init {
    self = [super init];
    if (self) {
        NSURLSessionConfiguration *cfg = [NSURLSessionConfiguration defaultSessionConfiguration];
        cfg.timeoutIntervalForRequest = 8.0;
        cfg.timeoutIntervalForResource = 15.0;
        cfg.requestCachePolicy = NSURLRequestReloadIgnoringLocalCacheData;
        cfg.HTTPAdditionalHeaders = @{
            @"User-Agent": kDOAdsUserAgent,
        };
        _session = [NSURLSession sessionWithConfiguration:cfg];
        _imageCache = [[NSCache alloc] init];
        _imageCache.countLimit = 24;
        _pendingCallbacks = [NSMutableArray array];
    }
    return self;
}

- (NSString *)configURLString {
    NSString *fromPlist = [[NSBundle mainBundle] objectForInfoDictionaryKey:@"DSAdsConfigURL"];
    if ([fromPlist isKindOfClass:[NSString class]] && [fromPlist hasPrefix:@"https://"]) {
        return fromPlist;
    }
    return kDODefaultAdsConfigURL;
}

- (NSString *)diskCacheDirectory {
    NSArray<NSString *> *paths = NSSearchPathForDirectoriesInDomains(NSCachesDirectory, NSUserDomainMask, YES);
    NSString *dir = [(paths.firstObject ?: NSTemporaryDirectory()) stringByAppendingPathComponent:@"DopamineSAds"];
    [[NSFileManager defaultManager] createDirectoryAtPath:dir withIntermediateDirectories:YES attributes:nil error:nil];
    return dir;
}

- (NSString *)safeCacheFilenameForItem:(DORemoteAdItem *)item {
    NSString *raw = item.itemID.length > 0 ? item.itemID : [NSString stringWithFormat:@"img_%lu", (unsigned long)item.imageURL.hash];
    NSCharacterSet *allowed = [NSCharacterSet characterSetWithCharactersInString:@"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-"];
    NSMutableString *clean = [NSMutableString stringWithCapacity:raw.length];
    for (NSUInteger i = 0; i < raw.length; i++) {
        unichar c = [raw characterAtIndex:i];
        if ([allowed characterIsMember:c]) {
            [clean appendFormat:@"%C", c];
        } else {
            [clean appendString:@"_"];
        }
    }
    return clean.length > 0 ? clean : @"ad_slide.webp";
}

+ (nullable NSString *)sanitizeHTTPURLString:(nullable NSString *)raw {
    if (![raw isKindOfClass:[NSString class]]) return nil;
    NSString *trimmed = [raw stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
    if (trimmed.length == 0) return nil;
    if (![trimmed.lowercaseString hasPrefix:@"https://"] && ![trimmed.lowercaseString hasPrefix:@"http://"]) {
        if ([trimmed containsString:@"."] && ![trimmed containsString:@" "]) {
            trimmed = [@"https://" stringByAppendingString:trimmed];
        } else {
            return nil;
        }
    }
    NSURL *u = [NSURL URLWithString:trimmed];
    if (!u || !u.host.length) return nil;
    NSString *scheme = u.scheme.lowercaseString;
    if (![scheme isEqualToString:@"https"] && ![scheme isEqualToString:@"http"]) return nil;
    return u.absoluteString;
}

- (void)fetchAdsWithCompletion:(void (^)(NSArray<DORemoteAdItem *> *slides, NSTimeInterval minDisplaySec))completion {
    if (!completion) return;
    NSTimeInterval now = [[NSDate date] timeIntervalSince1970];
    @synchronized (self) {
        if (self.cachedSlides != nil && (now - self.lastFetchUnix) < kDOConfigRefreshTTL) {
            NSArray<DORemoteAdItem *> *slides = self.cachedSlides;
            NSTimeInterval minSec = self.cachedMinDisplaySec;
            dispatch_async(dispatch_get_main_queue(), ^{
                completion(slides, minSec);
            });
            return;
        }
        [self.pendingCallbacks addObject:[completion copy]];
        if (self.fetchInFlight) return;
        self.fetchInFlight = YES;
    }

    int64_t tsMs = (int64_t)(now * 1000.0);
    NSString *base = [self configURLString];
    NSString *sep = [base containsString:@"?"] ? @"&" : @"?";
    NSURL *url = [NSURL URLWithString:[NSString stringWithFormat:@"%@%@_t=%lld", base, sep, tsMs]];
    NSMutableURLRequest *req = [NSMutableURLRequest requestWithURL:url];
    [req setValue:kDOAdsUserAgent forHTTPHeaderField:@"User-Agent"];
    [req setValue:@"application/json, */*" forHTTPHeaderField:@"Accept"];

    __weak typeof(self) weakSelf = self;
    NSURLSessionDataTask *task = [self.session dataTaskWithRequest:req completionHandler:^(NSData * _Nullable data, NSURLResponse * _Nullable response, NSError * _Nullable error) {
        __strong typeof(weakSelf) strongSelf = weakSelf;
        if (!strongSelf) return;

        NSArray<DORemoteAdItem *> *resultSlides = @[];
        NSTimeInterval minSec = 0;

        NSHTTPURLResponse *http = [response isKindOfClass:[NSHTTPURLResponse class]] ? (NSHTTPURLResponse *)response : nil;
        if (!error && http.statusCode == 200 && data.length > 0) {
            NSDictionary *cfg = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
            if ([cfg isKindOfClass:[NSDictionary class]] && [cfg[@"enabled"] boolValue] && [cfg[@"items"] isKindOfClass:[NSArray class]]) {
                minSec = MAX(0.0, [cfg[@"min_display_sec"] doubleValue]);
                NSMutableArray<DORemoteAdItem *> *hero = [NSMutableArray array];
                NSMutableArray<DORemoteAdItem *> *preroll = [NSMutableArray array];

                for (id entry in (NSArray *)cfg[@"items"]) {
                    if (![entry isKindOfClass:[NSDictionary class]]) continue;
                    NSDictionary *d = (NSDictionary *)entry;
                    NSString *imgURL = [DORemoteAdsStore sanitizeHTTPURLString:d[@"image_url"]];
                    if (imgURL.length == 0) continue;

                    DORemoteAdItem *item = [[DORemoteAdItem alloc] init];
                    item.itemID = [d[@"id"] isKindOfClass:[NSString class]] ? d[@"id"] : @"";
                    item.imageURL = imgURL;
                    item.title = [d[@"title"] isKindOfClass:[NSString class]] ? d[@"title"] : @"";
                    item.subtitle = [d[@"subtitle"] isKindOfClass:[NSString class]] ? d[@"subtitle"] : @"";
                    item.qrLabel = [d[@"qr_label"] isKindOfClass:[NSString class]] ? d[@"qr_label"] : @"";

                    NSString *target = [DORemoteAdsStore sanitizeHTTPURLString:d[@"qr_url"]]
                        ?: [DORemoteAdsStore sanitizeHTTPURLString:d[@"link_url"]]
                        ?: [DORemoteAdsStore sanitizeHTTPURLString:d[@"url"]]
                        ?: [DORemoteAdsStore sanitizeHTTPURLString:item.subtitle];
                    item.targetURL = target ?: @"";

                    if ([item.qrLabel.uppercaseString isEqualToString:@"HERO_SLIDE"]) {
                        [hero addObject:item];
                    } else {
                        [preroll addObject:item];
                    }
                }
                resultSlides = hero.count > 0 ? [hero copy] : [preroll copy];
            }
        }

        NSArray<void (^)(NSArray<DORemoteAdItem *> *, NSTimeInterval)> *callbacks = nil;
        @synchronized (strongSelf) {
            if (http.statusCode == 200) {
                strongSelf.cachedSlides = resultSlides;
                strongSelf.cachedMinDisplaySec = minSec;
                strongSelf.lastFetchUnix = [[NSDate date] timeIntervalSince1970];
            } else if (strongSelf.cachedSlides != nil) {
                resultSlides = strongSelf.cachedSlides;
                minSec = strongSelf.cachedMinDisplaySec;
            }
            strongSelf.fetchInFlight = NO;
            callbacks = [strongSelf.pendingCallbacks copy];
            [strongSelf.pendingCallbacks removeAllObjects];
        }

        dispatch_async(dispatch_get_main_queue(), ^{
            for (void (^cb)(NSArray<DORemoteAdItem *> *, NSTimeInterval) in callbacks) {
                cb(resultSlides, minSec);
            }
        });
    }];
    [task resume];
}

- (void)loadImageForItem:(DORemoteAdItem *)item completion:(void (^)(UIImage * _Nullable image))completion {
    if (!item || item.imageURL.length == 0) {
        if (completion) dispatch_async(dispatch_get_main_queue(), ^{ completion(nil); });
        return;
    }
    if (item.decodedImage) {
        if (completion) dispatch_async(dispatch_get_main_queue(), ^{ completion(item.decodedImage); });
        return;
    }
    UIImage *memImg = [self.imageCache objectForKey:item.imageURL];
    if (memImg) {
        item.decodedImage = memImg;
        if (completion) dispatch_async(dispatch_get_main_queue(), ^{ completion(memImg); });
        return;
    }

    NSString *diskPath = [[self diskCacheDirectory] stringByAppendingPathComponent:[self safeCacheFilenameForItem:item]];
    if ([[NSFileManager defaultManager] fileExistsAtPath:diskPath]) {
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            NSData *diskData = [NSData dataWithContentsOfFile:diskPath];
            UIImage *img = diskData.length > 0 ? [UIImage imageWithData:diskData] : nil;
            if (img) {
                [self.imageCache setObject:img forKey:item.imageURL];
                item.decodedImage = img;
                if (completion) {
                    dispatch_async(dispatch_get_main_queue(), ^{ completion(img); });
                }
                return;
            }
            [[NSFileManager defaultManager] removeItemAtPath:diskPath error:nil];
            [self downloadImageForItem:item diskPath:diskPath completion:completion];
        });
        return;
    }

    [self downloadImageForItem:item diskPath:diskPath completion:completion];
}

- (void)downloadImageForItem:(DORemoteAdItem *)item
                    diskPath:(NSString *)diskPath
                  completion:(void (^)(UIImage * _Nullable image))completion {
    NSURL *url = [NSURL URLWithString:item.imageURL];
    if (!url) {
        if (completion) dispatch_async(dispatch_get_main_queue(), ^{ completion(nil); });
        return;
    }
    NSMutableURLRequest *req = [NSMutableURLRequest requestWithURL:url];
    [req setValue:kDOAdsUserAgent forHTTPHeaderField:@"User-Agent"];
    [req setValue:@"image/webp,image/png,image/jpeg,image/*;q=0.8,*/*;q=0.5" forHTTPHeaderField:@"Accept"];

    __weak typeof(self) weakSelf = self;
    NSURLSessionDataTask *task = [self.session dataTaskWithRequest:req completionHandler:^(NSData * _Nullable data, NSURLResponse * _Nullable response, NSError * _Nullable error) {
        __strong typeof(weakSelf) strongSelf = weakSelf;
        if (!strongSelf) return;
        NSHTTPURLResponse *http = [response isKindOfClass:[NSHTTPURLResponse class]] ? (NSHTTPURLResponse *)response : nil;
        UIImage *img = nil;
        if (!error && http.statusCode == 200 && data.length > 0 && data.length < (8 * 1024 * 1024)) {
            img = [UIImage imageWithData:data];
            if (img) {
                [data writeToFile:diskPath atomically:YES];
                [strongSelf.imageCache setObject:img forKey:item.imageURL];
                item.decodedImage = img;
            }
        }
        if (completion) {
            dispatch_async(dispatch_get_main_queue(), ^{
                completion(img);
            });
        }
    }];
    [task resume];
}

@end

#pragma mark - DOAdBannerView

@interface DOAdBannerView ()
@property (nonatomic, strong) UIImageView *imageView;
@property (nonatomic, strong) UIView *badgePill;
@property (nonatomic, strong) UILabel *badgeLabel;
@property (nonatomic, strong) UIStackView *dotsStack;
@property (nonatomic, strong) NSArray<DORemoteAdItem *> *slides;
@property (nonatomic, assign) NSUInteger currentIndex;
@property (nonatomic, assign) NSTimeInterval rotateInterval;
@property (nonatomic, strong, nullable) NSTimer *rotateTimer;
@property (nonatomic, assign) BOOL paused;
@property (nonatomic, assign) BOOL isShowingAd;
@end

@implementation DOAdBannerView

+ (CGFloat)recommendedHeightForWidth:(CGFloat)width {
    if (width <= 0) return 72.0;
    CGFloat ideal = floor(width / kDOHeroAspectRatio);
    return MIN(86.0, MAX(62.0, ideal));
}

- (instancetype)initWithFrame:(CGRect)frame {
    self = [super initWithFrame:frame];
    if (self) {
        _rotateInterval = kDODefaultRotateInterval;
        self.translatesAutoresizingMaskIntoConstraints = NO;
        self.hidden = YES;
        self.alpha = 0.0;
        self.clipsToBounds = YES;
        self.backgroundColor = [UIColor colorWithRed:0.05 green:0.08 blue:0.10 alpha:0.86];
        self.layer.cornerRadius = 13.0;
        self.layer.cornerCurve = kCACornerCurveContinuous;
        self.layer.borderWidth = 0.75;
        self.layer.borderColor = [UIColor colorWithWhite:1.0 alpha:0.18].CGColor;
        self.isAccessibilityElement = YES;
        self.accessibilityTraits = UIAccessibilityTraitLink;

        _imageView = [[UIImageView alloc] init];
        _imageView.translatesAutoresizingMaskIntoConstraints = NO;
        _imageView.contentMode = UIViewContentModeScaleAspectFill;
        _imageView.clipsToBounds = YES;
        [self addSubview:_imageView];

        // Subtle corner indicator showing the banner is clickable without obscuring artwork.
        _badgePill = [[UIView alloc] init];
        _badgePill.translatesAutoresizingMaskIntoConstraints = NO;
        _badgePill.backgroundColor = [UIColor colorWithWhite:0.0 alpha:0.46];
        _badgePill.layer.cornerRadius = 7.0;
        _badgePill.layer.cornerCurve = kCACornerCurveContinuous;
        _badgePill.userInteractionEnabled = NO;
        [self addSubview:_badgePill];

        _badgeLabel = [[UILabel alloc] init];
        _badgeLabel.translatesAutoresizingMaskIntoConstraints = NO;
        _badgeLabel.text = @"QC ↗";
        _badgeLabel.font = [UIFont systemFontOfSize:9.5 weight:UIFontWeightSemibold];
        _badgeLabel.textColor = [UIColor colorWithWhite:1.0 alpha:0.88];
        [_badgePill addSubview:_badgeLabel];

        // Subtle pagination dots at bottom-center when multiple slides exist.
        _dotsStack = [[UIStackView alloc] init];
        _dotsStack.translatesAutoresizingMaskIntoConstraints = NO;
        _dotsStack.axis = UILayoutConstraintAxisHorizontal;
        _dotsStack.spacing = 4.0;
        _dotsStack.alignment = UIStackViewAlignmentCenter;
        _dotsStack.userInteractionEnabled = NO;
        [self addSubview:_dotsStack];

        [NSLayoutConstraint activateConstraints:@[
            [_imageView.topAnchor constraintEqualToAnchor:self.topAnchor],
            [_imageView.bottomAnchor constraintEqualToAnchor:self.bottomAnchor],
            [_imageView.leadingAnchor constraintEqualToAnchor:self.leadingAnchor],
            [_imageView.trailingAnchor constraintEqualToAnchor:self.trailingAnchor],

            [_badgePill.topAnchor constraintEqualToAnchor:self.topAnchor constant:5],
            [_badgePill.trailingAnchor constraintEqualToAnchor:self.trailingAnchor constant:-6],
            [_badgeLabel.topAnchor constraintEqualToAnchor:_badgePill.topAnchor constant:2],
            [_badgeLabel.bottomAnchor constraintEqualToAnchor:_badgePill.bottomAnchor constant:-2],
            [_badgeLabel.leadingAnchor constraintEqualToAnchor:_badgePill.leadingAnchor constant:5],
            [_badgeLabel.trailingAnchor constraintEqualToAnchor:_badgePill.trailingAnchor constant:-5],

            [_dotsStack.centerXAnchor constraintEqualToAnchor:self.centerXAnchor],
            [_dotsStack.bottomAnchor constraintEqualToAnchor:self.bottomAnchor constant:-4],
        ]];

        UITapGestureRecognizer *tap = [[UITapGestureRecognizer alloc] initWithTarget:self action:@selector(handleTap)];
        [self addGestureRecognizer:tap];

        UISwipeGestureRecognizer *swipeLeft = [[UISwipeGestureRecognizer alloc] initWithTarget:self action:@selector(handleSwipeLeft)];
        swipeLeft.direction = UISwipeGestureRecognizerDirectionLeft;
        [self addGestureRecognizer:swipeLeft];

        UISwipeGestureRecognizer *swipeRight = [[UISwipeGestureRecognizer alloc] initWithTarget:self action:@selector(handleSwipeRight)];
        swipeRight.direction = UISwipeGestureRecognizerDirectionRight;
        [self addGestureRecognizer:swipeRight];

        [[NSNotificationCenter defaultCenter] addObserver:self
                                                 selector:@selector(appDidEnterBackground)
                                                     name:UIApplicationDidEnterBackgroundNotification
                                                   object:nil];
        [[NSNotificationCenter defaultCenter] addObserver:self
                                                 selector:@selector(appWillEnterForeground)
                                                     name:UIApplicationWillEnterForegroundNotification
                                                   object:nil];
    }
    return self;
}

- (void)dealloc {
    [self stopTimer];
    [[NSNotificationCenter defaultCenter] removeObserver:self];
}

- (void)appDidEnterBackground {
    [self stopTimer];
}

- (void)appWillEnterForeground {
    if (!self.paused) {
        [self loadAdsIfNeeded];
        if (self.isShowingAd && self.slides.count > 1) {
            [self startTimer];
        }
    }
}

- (void)pauseRotation {
    self.paused = YES;
    [self stopTimer];
}

- (void)resumeRotation {
    self.paused = NO;
    if (self.isShowingAd && self.slides.count > 1) {
        [self startTimer];
    }
}

- (void)stopTimer {
    [self.rotateTimer invalidate];
    self.rotateTimer = nil;
}

- (void)startTimer {
    [self stopTimer];
    if (self.paused || self.slides.count <= 1) return;
    __weak typeof(self) weakSelf = self;
    self.rotateTimer = [NSTimer scheduledTimerWithTimeInterval:self.rotateInterval repeats:YES block:^(NSTimer * _Nonnull timer) {
        (void)timer;
        [weakSelf advanceBy:1];
    }];
}

- (void)loadAdsIfNeeded {
    __weak typeof(self) weakSelf = self;
    [[DORemoteAdsStore sharedStore] fetchAdsWithCompletion:^(NSArray<DORemoteAdItem *> *slides, NSTimeInterval minDisplaySec) {
        __strong typeof(weakSelf) strongSelf = weakSelf;
        if (!strongSelf) return;
        strongSelf.rotateInterval = MAX(kDODefaultRotateInterval, minDisplaySec);
        if (slides.count == 0) {
            [strongSelf setHasVisibleAd:NO];
            return;
        }
        strongSelf.slides = slides;
        if (strongSelf.currentIndex >= slides.count) {
            strongSelf.currentIndex = 0;
        }
        [strongSelf rebuildDots];
        [strongSelf showSlideAtIndex:strongSelf.currentIndex animated:NO];
        // Pre-warm remaining slides in background so transitions never stutter.
        for (NSUInteger i = 0; i < slides.count; i++) {
            if (i == strongSelf.currentIndex) continue;
            [[DORemoteAdsStore sharedStore] loadImageForItem:slides[i] completion:nil];
        }
    }];
}

- (void)setHasVisibleAd:(BOOL)visible {
    BOOL changed = (self.isShowingAd != visible);
    self.isShowingAd = visible;
    if (!visible) {
        [self stopTimer];
        self.hidden = YES;
        self.alpha = 0.0;
    } else {
        if (self.hidden) {
            self.hidden = NO;
            [UIView animateWithDuration:0.3 animations:^{
                self.alpha = 1.0;
            }];
        }
        [self startTimer];
    }
    if (changed && self.onVisibilityChanged) {
        self.onVisibilityChanged(visible);
    }
}

- (void)rebuildDots {
    for (UIView *v in [self.dotsStack.arrangedSubviews copy]) {
        [self.dotsStack removeArrangedSubview:v];
        [v removeFromSuperview];
    }
    NSUInteger count = self.slides.count;
    self.dotsStack.hidden = (count <= 1);
    if (count <= 1) return;
    NSUInteger maxDots = MIN(count, 8);
    for (NSUInteger i = 0; i < maxDots; i++) {
        UIView *dot = [[UIView alloc] init];
        dot.translatesAutoresizingMaskIntoConstraints = NO;
        dot.layer.cornerRadius = 2.25;
        dot.backgroundColor = [UIColor colorWithWhite:1.0 alpha:(i == self.currentIndex ? 0.92 : 0.35)];
        [NSLayoutConstraint activateConstraints:@[
            [dot.widthAnchor constraintEqualToConstant:4.5],
            [dot.heightAnchor constraintEqualToConstant:4.5],
        ]];
        [self.dotsStack addArrangedSubview:dot];
    }
}

- (void)updateDotHighlight {
    NSArray<UIView *> *dots = self.dotsStack.arrangedSubviews;
    for (NSUInteger i = 0; i < dots.count; i++) {
        dots[i].backgroundColor = [UIColor colorWithWhite:1.0 alpha:(i == self.currentIndex ? 0.92 : 0.35)];
    }
}

- (void)showSlideAtIndex:(NSUInteger)idx animated:(BOOL)animated {
    if (idx >= self.slides.count) return;
    DORemoteAdItem *item = self.slides[idx];
    __weak typeof(self) weakSelf = self;
    [[DORemoteAdsStore sharedStore] loadImageForItem:item completion:^(UIImage * _Nullable image) {
        __strong typeof(weakSelf) strongSelf = weakSelf;
        if (!strongSelf) return;
        if (!image) {
            if (!strongSelf.isShowingAd && (idx + 1) < strongSelf.slides.count) {
                [strongSelf showSlideAtIndex:(idx + 1) animated:NO];
            }
            return;
        }
        strongSelf.currentIndex = idx;
        strongSelf.accessibilityLabel = item.title.length > 0 ? item.title : @"Quảng cáo";
        [strongSelf updateDotHighlight];

        if (animated && strongSelf.isShowingAd) {
            [UIView transitionWithView:strongSelf.imageView
                              duration:0.42
                               options:UIViewAnimationOptionTransitionCrossDissolve
                            animations:^{
                strongSelf.imageView.image = image;
            } completion:nil];
        } else {
            strongSelf.imageView.image = image;
        }
        [strongSelf setHasVisibleAd:YES];
    }];
}

- (void)advanceBy:(NSInteger)delta {
    if (self.slides.count <= 1) return;
    NSInteger count = (NSInteger)self.slides.count;
    NSInteger next = ((NSInteger)self.currentIndex + delta) % count;
    if (next < 0) next += count;
    [self showSlideAtIndex:(NSUInteger)next animated:YES];
}

- (void)handleSwipeLeft {
    [self advanceBy:1];
    [self startTimer];
}

- (void)handleSwipeRight {
    [self advanceBy:-1];
    [self startTimer];
}

- (void)handleTap {
    if (self.currentIndex >= self.slides.count) return;
    DORemoteAdItem *item = self.slides[self.currentIndex];
    NSURL *url = item.targetURL.length > 0 ? [NSURL URLWithString:item.targetURL] : nil;
    if (!url) return;

    [UIView animateWithDuration:0.08 animations:^{
        self.transform = CGAffineTransformMakeScale(0.985, 0.985);
    } completion:^(BOOL finished) {
        (void)finished;
        [UIView animateWithDuration:0.12 animations:^{
            self.transform = CGAffineTransformIdentity;
        }];
    }];

    [[UIApplication sharedApplication] openURL:url options:@{} completionHandler:nil];
}

@end
