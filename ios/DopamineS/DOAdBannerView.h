#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

/// Remote-configured rotating banner backed by Cloudflare Workers JSON (`config.json`).
/// Uses Auto Layout height = 0 when disabled/unloaded and never overlaps sibling controls.
@interface DOAdBannerView : UIView

/// Called on main thread whenever visibility changes (YES when >= 1 slide image is ready).
@property (nonatomic, copy, nullable) void (^onVisibilityChanged)(BOOL hasVisibleAd);

/// Starts fetching remote config (with short memory/disk cache) and begins rotation once ready.
- (void)loadAdsIfNeeded;

/// Pause / resume automatic slide rotation (e.g. viewWillAppear / viewDidDisappear).
- (void)pauseRotation;
- (void)resumeRotation;

/// Recommended banner height for a given container width preserving the 1920x420 hero ratio.
+ (CGFloat)recommendedHeightForWidth:(CGFloat)width;

@end

NS_ASSUME_NONNULL_END
