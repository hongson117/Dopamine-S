#!/usr/bin/env python3
"""
Surgical, idempotent patcher that integrates Dopamine-S standalone daily self-renewal
(pure UIKit iOS 15.0+ + Rust staticlib libdopamine_renew.a) into an upstream checkout
of opa334/Dopamine (3.0.13, commit 5b1d2c1c3bf54dd8e3641d29c60cd3a0c13cde88).

Upstream BaseBin, Packages, and all 9 Exploit frameworks remain 100% untouched.
"""

import argparse
import os
import plistlib
import shutil
import sys
from pathlib import Path


def patch_file_once(path: Path, anchor: str, replacement: str, marker: str) -> None:
    text = path.read_text(encoding="utf-8")
    if marker in text:
        print(f"[skip] already patched: {path}")
        return
    if anchor not in text:
        raise RuntimeError(f"Anchor not found in {path}:\n{anchor}")
    updated = text.replace(anchor, replacement, 1)
    path.write_text(updated, encoding="utf-8")
    print(f"[patched] {path}")


VARIANT_CONFIG = {
    "rootless": {
        "bundle_id": "com.hongson117.dopamines",
        "display_name": "Dopamine-S",
        "url_name": "com.hongson117.dopamines.callback",
        "url_scheme": "dopamine-s",
        "bg_tasks": [
            "com.hongson117.dopamines.apprefresh",
            "com.hongson117.dopamines.processing",
        ],
    },
    "roothide": {
        "bundle_id": "com.hongson117.dopamines-roothide",
        "display_name": "Dopamine-RH",
        "url_name": "com.hongson117.dopamines-roothide.callback",
        "url_scheme": "dopamine-s-rh",
        "bg_tasks": [
            "com.hongson117.dopamines-roothide.apprefresh",
            "com.hongson117.dopamines-roothide.processing",
        ],
    },
}


def patch_info_plist(plist_path: Path, cfg: dict, release_tag: str) -> None:
    with plist_path.open("rb") as f:
        info = plistlib.load(f)

    info["CFBundleDisplayName"] = cfg["display_name"]
    info["DSReleaseTag"] = release_tag
    info["DSGitHubRepo"] = "hongson117/Dopamine-S"
    info["DSAdsConfigURL"] = "https://torrplayer-ads.liensonoptic-vn.workers.dev/config.json"
    # Required for USB HouseArrest `vend_documents` staging of pairing.plist on both Apple ID & .p12;
    # DORenewManager immediately moves staged files into backup-excluded Library/Application Support.
    info["UIFileSharingEnabled"] = True
    if "LSSupportsOpeningDocumentsInPlace" not in info:
        info["LSSupportsOpeningDocumentsInPlace"] = False
    info["UIBackgroundModes"] = ["fetch", "processing"]
    info["BGTaskSchedulerPermittedIdentifiers"] = list(cfg["bg_tasks"])
    info["CFBundleURLTypes"] = [
        {
            "CFBundleURLName": cfg["url_name"],
            "CFBundleURLSchemes": [cfg["url_scheme"]],
        }
    ]
    info["LSApplicationQueriesSchemes"] = ["localdevvpn", "stosvpn", "karing", "sing-box", "wireguard", "apple-magnifier"]
    info["NSLocalNetworkUsageDescription"] = (
        f"{cfg['display_name']} sử dụng kết nối loopback Karing / WireGuard / LocalDevVPN (10.7.0.1) để tự gia hạn chứng chỉ hàng ngày trên thiết bị."
    )

    with plist_path.open("wb") as f:
        plistlib.dump(info, f, fmt=plistlib.FMT_XML)
    print(f"[patched] {plist_path} (DSReleaseTag={release_tag})")


def patch_pbxproj(pbx_path: Path, cfg: dict) -> None:
    text = pbx_path.read_text(encoding="utf-8")
    if "DORenewManager.m" in text:
        print(f"[skip] pbxproj already patched: {pbx_path}")
        return

    # Deterministic 24-hex Xcode object IDs unique to Dopamine-S
    ID_MGR_FILE   = "D5A100012F00000100AA0001"
    ID_MGR_BUILD  = "D5A100022F00000100AA0002"
    ID_VC_FILE    = "D5A100032F00000100AA0003"
    ID_VC_BUILD   = "D5A100042F00000100AA0004"
    ID_LIB_FILE   = "D5A100052F00000100AA0005"
    ID_LIB_BUILD  = "D5A100062F00000100AA0006"
    ID_MGR_HDR    = "D5A100072F00000100AA0007"
    ID_VC_HDR     = "D5A100082F00000100AA0008"
    ID_C_HDR      = "D5A100092F00000100AA0009"
    ID_AD_HDR     = "D5A1000A2F00000100AA000A"
    ID_AD_FILE    = "D5A1000B2F00000100AA000B"
    ID_AD_BUILD   = "D5A1000C2F00000100AA000C"

    replacements = [
        # 1. PBXBuildFile entries (ObjC sources)
        (
            "\t\t8C71981A2ABF0E82003C6658 /* DOAppDelegate.m in Sources */ = {isa = PBXBuildFile; fileRef = 8C7198192ABF0E82003C6658 /* DOAppDelegate.m */; };",
            "\t\t8C71981A2ABF0E82003C6658 /* DOAppDelegate.m in Sources */ = {isa = PBXBuildFile; fileRef = 8C7198192ABF0E82003C6658 /* DOAppDelegate.m */; };\n"
            f"\t\t{ID_MGR_BUILD} /* DORenewManager.m in Sources */ = {{isa = PBXBuildFile; fileRef = {ID_MGR_FILE} /* DORenewManager.m */; }};\n"
            f"\t\t{ID_VC_BUILD} /* DORenewViewController.m in Sources */ = {{isa = PBXBuildFile; fileRef = {ID_VC_FILE} /* DORenewViewController.m */; }};\n"
            f"\t\t{ID_AD_BUILD} /* DOAdBannerView.m in Sources */ = {{isa = PBXBuildFile; fileRef = {ID_AD_FILE} /* DOAdBannerView.m */; }};",
        ),
        # 2. PBXBuildFile entry (Rust staticlib)
        (
            "\t\t8CDD08412B4F6D8700A32B61 /* libgrabkernel2.a in Frameworks */ = {isa = PBXBuildFile; fileRef = 8CDD083B2B4F6D8200A32B61 /* libgrabkernel2.a */; };",
            "\t\t8CDD08412B4F6D8700A32B61 /* libgrabkernel2.a in Frameworks */ = {isa = PBXBuildFile; fileRef = 8CDD083B2B4F6D8200A32B61 /* libgrabkernel2.a */; };\n"
            f"\t\t{ID_LIB_BUILD} /* libdopamine_renew.a in Frameworks */ = {{isa = PBXBuildFile; fileRef = {ID_LIB_FILE} /* libdopamine_renew.a */; }};",
        ),
        # 3. PBXFileReference entries (ObjC sources & headers)
        (
            "\t\t8C7198192ABF0E82003C6658 /* DOAppDelegate.m */ = {isa = PBXFileReference; lastKnownFileType = sourcecode.c.objc; path = DOAppDelegate.m; sourceTree = \"<group>\"; };",
            "\t\t8C7198192ABF0E82003C6658 /* DOAppDelegate.m */ = {isa = PBXFileReference; lastKnownFileType = sourcecode.c.objc; path = DOAppDelegate.m; sourceTree = \"<group>\"; };\n"
            f"\t\t{ID_MGR_HDR} /* DORenewManager.h */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.c.h; path = DORenewManager.h; sourceTree = \"<group>\"; }};\n"
            f"\t\t{ID_MGR_FILE} /* DORenewManager.m */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.c.objc; path = DORenewManager.m; sourceTree = \"<group>\"; }};\n"
            f"\t\t{ID_VC_HDR} /* DORenewViewController.h */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.c.h; path = DORenewViewController.h; sourceTree = \"<group>\"; }};\n"
            f"\t\t{ID_VC_FILE} /* DORenewViewController.m */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.c.objc; path = DORenewViewController.m; sourceTree = \"<group>\"; }};\n"
            f"\t\t{ID_AD_HDR} /* DOAdBannerView.h */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.c.h; path = DOAdBannerView.h; sourceTree = \"<group>\"; }};\n"
            f"\t\t{ID_AD_FILE} /* DOAdBannerView.m */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.c.objc; path = DOAdBannerView.m; sourceTree = \"<group>\"; }};\n"
            f"\t\t{ID_C_HDR} /* dopamine_renew.h */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.c.h; path = dopamine_renew.h; sourceTree = \"<group>\"; }};",
        ),
        # 4. PBXFileReference entry (Rust staticlib)
        (
            "\t\t8CDD083B2B4F6D8200A32B61 /* libgrabkernel2.a */ = {isa = PBXFileReference; lastKnownFileType = archive.ar; name = libgrabkernel2.a; path = Dopamine/Dependencies/libgrabkernel2.a; sourceTree = \"<group>\"; };",
            "\t\t8CDD083B2B4F6D8200A32B61 /* libgrabkernel2.a */ = {isa = PBXFileReference; lastKnownFileType = archive.ar; name = libgrabkernel2.a; path = Dopamine/Dependencies/libgrabkernel2.a; sourceTree = \"<group>\"; };\n"
            f"\t\t{ID_LIB_FILE} /* libdopamine_renew.a */ = {{isa = PBXFileReference; lastKnownFileType = archive.ar; name = libdopamine_renew.a; path = Dopamine/Dependencies/libdopamine_renew.a; sourceTree = \"<group>\"; }};",
        ),
        # 5. PBXFrameworksBuildPhase
        (
            "\t\t\t\t8CDD08412B4F6D8700A32B61 /* libgrabkernel2.a in Frameworks */,",
            "\t\t\t\t8CDD08412B4F6D8700A32B61 /* libgrabkernel2.a in Frameworks */,\n"
            f"\t\t\t\t{ID_LIB_BUILD} /* libdopamine_renew.a in Frameworks */,",
        ),
        # 6. Frameworks PBXGroup
        (
            "\t\t\t\t8CDD083B2B4F6D8200A32B61 /* libgrabkernel2.a */,",
            "\t\t\t\t8CDD083B2B4F6D8200A32B61 /* libgrabkernel2.a */,\n"
            f"\t\t\t\t{ID_LIB_FILE} /* libdopamine_renew.a */,",
        ),
        # 7. App Delegates PBXGroup
        (
            "\t\t\t\t8C7198192ABF0E82003C6658 /* DOAppDelegate.m */,",
            "\t\t\t\t8C7198192ABF0E82003C6658 /* DOAppDelegate.m */,\n"
            f"\t\t\t\t{ID_MGR_HDR} /* DORenewManager.h */,\n"
            f"\t\t\t\t{ID_MGR_FILE} /* DORenewManager.m */,\n"
            f"\t\t\t\t{ID_VC_HDR} /* DORenewViewController.h */,\n"
            f"\t\t\t\t{ID_VC_FILE} /* DORenewViewController.m */,\n"
            f"\t\t\t\t{ID_AD_HDR} /* DOAdBannerView.h */,\n"
            f"\t\t\t\t{ID_AD_FILE} /* DOAdBannerView.m */,\n"
            f"\t\t\t\t{ID_C_HDR} /* dopamine_renew.h */,",
        ),
        # 8. PBXSourcesBuildPhase
        (
            "\t\t\t\t8C71981A2ABF0E82003C6658 /* DOAppDelegate.m in Sources */,",
            "\t\t\t\t8C71981A2ABF0E82003C6658 /* DOAppDelegate.m in Sources */,\n"
            f"\t\t\t\t{ID_MGR_BUILD} /* DORenewManager.m in Sources */,\n"
            f"\t\t\t\t{ID_VC_BUILD} /* DORenewViewController.m in Sources */,\n"
            f"\t\t\t\t{ID_AD_BUILD} /* DOAdBannerView.m in Sources */,",
        ),
    ]

    for anchor, repl in replacements:
        if anchor not in text:
            raise RuntimeError(f"Expected anchor missing in project.pbxproj:\n{anchor}")
        text = text.replace(anchor, repl, 1)

    # 9. Update main Dopamine target Debug & Release buildSettings (both occurrences)
    target_bid = "\t\t\t\tPRODUCT_BUNDLE_IDENTIFIER = com.opa334.Dopamine;"
    new_settings = (
        f"\t\t\t\tINFOPLIST_KEY_CFBundleDisplayName = \"{cfg['display_name']}\";\n"
        "\t\t\t\tOTHER_LDFLAGS = (\n"
        "\t\t\t\t\t\"$(inherited)\",\n"
        "\t\t\t\t\t\"-framework\",\n"
        "\t\t\t\t\tSecurity,\n"
        "\t\t\t\t\t\"-framework\",\n"
        "\t\t\t\t\tBackgroundTasks,\n"
        "\t\t\t\t\t\"-framework\",\n"
        "\t\t\t\t\tUserNotifications,\n"
        "\t\t\t\t\t\"-framework\",\n"
        "\t\t\t\t\tUniformTypeIdentifiers,\n"
        "\t\t\t\t\t\"-lresolv\",\n"
        "\t\t\t\t);\n"
        f"\t\t\t\tPRODUCT_BUNDLE_IDENTIFIER = {cfg['bundle_id']};"
    )
    count = text.count(target_bid)
    if count < 2:
        raise RuntimeError(f"Expected >= 2 occurrences of {target_bid}, found {count}")
    text = text.replace(target_bid, new_settings)

    pbx_path.write_text(text, encoding="utf-8")
    print(f"[patched] {pbx_path} (updated {count} build configs)")


def patch_app_delegates_and_ui(dopamine_root: Path) -> None:
    app_dir = dopamine_root / "Application" / "Dopamine"

    # 1. DOAppDelegate.m
    patch_file_once(
        app_dir / "App Delegates" / "DOAppDelegate.m",
        '#import "DOAppDelegate.h"\n',
        '#import "DOAppDelegate.h"\n#import "DORenewManager.h"\n',
        '#import "DORenewManager.h"',
    )
    patch_file_once(
        app_dir / "App Delegates" / "DOAppDelegate.m",
        "    // Override point for customization after application launch.\n    return YES;",
        "    // Override point for customization after application launch.\n    [[DORenewManager sharedManager] applicationDidFinishLaunching];\n    return YES;",
        "applicationDidFinishLaunching",
    )

    # 2. DOSceneDelegate.m
    patch_file_once(
        app_dir / "App Delegates" / "DOSceneDelegate.m",
        '#import "DONavigationController.h"\n',
        '#import "DONavigationController.h"\n#import "DORenewManager.h"\n',
        '#import "DORenewManager.h"',
    )
    patch_file_once(
        app_dir / "App Delegates" / "DOSceneDelegate.m",
        "- (void)sceneDidBecomeActive:(UIScene *)scene {\n    // Called when the scene has moved from an inactive state to an active state.\n    // Use this method to restart any tasks that were paused (or not yet started) when the scene was inactive.\n}",
        "- (void)scene:(UIScene *)scene openURLContexts:(NSSet<UIOpenURLContext *> *)URLContexts {\n"
        "    for (UIOpenURLContext *ctx in URLContexts) {\n"
        "        [[DORenewManager sharedManager] handleIncomingURL:ctx.URL];\n"
        "    }\n"
        "}\n\n"
        "- (void)sceneDidBecomeActive:(UIScene *)scene {\n"
        "    [[DORenewManager sharedManager] applicationDidBecomeActive];\n"
        "}",
        "handleIncomingURL:",
    )

    # 3. DOMainViewController.m — add "Tự gia hạn" button + non-overlapping Cloudflare ad banner
    main_vc = app_dir / "UI" / "DOMainViewController.m"
    patch_file_once(
        main_vc,
        '#import "DOLogCrashViewController.h"\n',
        '#import "DOLogCrashViewController.h"\n#import "../App Delegates/DORenewViewController.h"\n#import "../App Delegates/DOAdBannerView.h"\n',
        'DOAdBannerView.h',
    )
    patch_file_once(
        main_vc,
        "@property(nonatomic) BOOL hideHomeIndicator;\n\n@end",
        "@property(nonatomic) BOOL hideHomeIndicator;\n"
        "@property (nonatomic, strong) DOAdBannerView *adBannerView;\n"
        "@property (nonatomic, strong) NSLayoutConstraint *adBannerHeightConstraint;\n"
        "@property (nonatomic, strong) NSLayoutConstraint *stackCenterYConstraint;\n"
        "@property (nonatomic, strong) NSLayoutConstraint *stackHeightConstraint;\n"
        "@property (nonatomic, assign) CGFloat stackBaseStatusBarHeight;\n\n@end",
        "adBannerHeightConstraint",
    )
    patch_file_once(
        main_vc,
        "    int statusBarHeight = fmax(15, [[UIApplication sharedApplication] keyWindow].safeAreaInsets.top - 20);\n\n"
        "    [NSLayoutConstraint activateConstraints:@[\n"
        "        [stackView.centerYAnchor constraintEqualToAnchor:self.view.centerYAnchor constant:statusBarHeight],//-35\n"
        "        [stackView.heightAnchor constraintEqualToAnchor:self.view.heightAnchor multiplier:[DOGlobalAppearance isHomeButtonDevice] ? 0.78 : 0.73]\n"
        "    ]];",
        "    int statusBarHeight = fmax(15, [[UIApplication sharedApplication] keyWindow].safeAreaInsets.top - 20);\n"
        "    self.stackBaseStatusBarHeight = (CGFloat)statusBarHeight;\n\n"
        "    self.adBannerView = [[DOAdBannerView alloc] initWithFrame:CGRectZero];\n"
        "    [self.view addSubview:self.adBannerView];\n"
        "    self.adBannerHeightConstraint = [self.adBannerView.heightAnchor constraintEqualToConstant:0.0];\n\n"
        "    self.stackCenterYConstraint = [stackView.centerYAnchor constraintEqualToAnchor:self.view.centerYAnchor constant:statusBarHeight];\n"
        "    self.stackCenterYConstraint.priority = UILayoutPriorityDefaultHigh;\n"
        "    self.stackHeightConstraint = [stackView.heightAnchor constraintEqualToAnchor:self.view.heightAnchor multiplier:[DOGlobalAppearance isHomeButtonDevice] ? 0.76 : 0.72];\n"
        "    self.stackHeightConstraint.priority = UILayoutPriorityDefaultHigh;\n\n"
        "    [NSLayoutConstraint activateConstraints:@[\n"
        "        self.stackCenterYConstraint,\n"
        "        self.stackHeightConstraint,\n"
        "        [stackView.topAnchor constraintGreaterThanOrEqualToAnchor:self.view.safeAreaLayoutGuide.topAnchor constant:8.0],\n"
        "        [stackView.bottomAnchor constraintLessThanOrEqualToAnchor:self.adBannerView.topAnchor constant:-12.0],\n"
        "        [self.adBannerView.leadingAnchor constraintEqualToAnchor:stackView.leadingAnchor],\n"
        "        [self.adBannerView.trailingAnchor constraintEqualToAnchor:stackView.trailingAnchor],\n"
        "        [self.adBannerView.bottomAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.bottomAnchor constant:-8.0],\n"
        "        self.adBannerHeightConstraint,\n"
        "    ]];\n\n"
        "    __weak typeof(self) weakMainSelf = self;\n"
        "    self.adBannerView.onVisibilityChanged = ^(BOOL hasVisibleAd) {\n"
        "        __strong typeof(weakMainSelf) strongSelf = weakMainSelf;\n"
        "        if (!strongSelf) return;\n"
        "        CGFloat bannerW = strongSelf.adBannerView.bounds.size.width;\n"
        "        if (bannerW <= 0) {\n"
        "            bannerW = MAX(280.0, strongSelf.view.bounds.size.width - (UI_PADDING * 2.0));\n"
        "            if ([[UIDevice currentDevice] userInterfaceIdiom] == UIUserInterfaceIdiomPad) {\n"
        "                bannerW = MIN(bannerW, UI_IPAD_MAX_WIDTH);\n"
        "            }\n"
        "        }\n"
        "        CGFloat targetH = hasVisibleAd ? [DOAdBannerView recommendedHeightForWidth:bannerW] : 0.0;\n"
        "        strongSelf.adBannerHeightConstraint.constant = targetH;\n"
        "        strongSelf.stackCenterYConstraint.constant = hasVisibleAd\n"
        "            ? (strongSelf.stackBaseStatusBarHeight - 36.0)\n"
        "            : strongSelf.stackBaseStatusBarHeight;\n"
        "        [UIView animateWithDuration:0.30 animations:^{\n"
        "            [strongSelf.view layoutIfNeeded];\n"
        "        }];\n"
        "    };\n"
        "    [self.adBannerView loadAdsIfNeeded];",
        "self.adBannerView = [[DOAdBannerView alloc]",
    )
    patch_file_once(
        main_vc,
        "    //Action Menu\n    DOActionMenuView *actionView = [[DOActionMenuView alloc] initWithActions:@[\n",
        "    //Action Menu\n    DOActionMenuView *actionView = [[DOActionMenuView alloc] initWithActions:@[\n"
        "        [UIAction actionWithTitle:@\"Tự gia hạn (7 ngày)\" image:[UIImage systemImageNamed:@\"arrow.triangle.2.circlepath\" withConfiguration:[DOGlobalAppearance smallIconImageConfiguration]] identifier:@\"auto-renew\" handler:^(__kindof UIAction * _Nonnull action) {\n"
        "            [self.navigationController pushViewController:[[DORenewViewController alloc] init] animated:YES];\n"
        "        }],\n",
        'identifier:@"auto-renew"',
    )
    patch_file_once(
        main_vc,
        "        [UIView animateWithDuration:0.75 delay:0 usingSpringWithDamping:0.9 initialSpringVelocity:2.0  options: UIViewAnimationOptionCurveEaseInOut animations:^{\n"
        "            [headerView setTransform:CGAffineTransformMakeTranslation(0, -25)];\n"
        "            self.updateButton.alpha = 0;\n"
        "        } completion:nil];",
        "        self.adBannerView.userInteractionEnabled = NO;\n"
        "        [self.adBannerView pauseRotation];\n"
        "        [UIView animateWithDuration:0.75 delay:0 usingSpringWithDamping:0.9 initialSpringVelocity:2.0  options: UIViewAnimationOptionCurveEaseInOut animations:^{\n"
        "            [headerView setTransform:CGAffineTransformMakeTranslation(0, -25)];\n"
        "            self.updateButton.alpha = 0;\n"
        "            self.adBannerView.alpha = 0;\n"
        "        } completion:nil];",
        "self.adBannerView.alpha = 0;",
    )
    patch_file_once(
        main_vc,
        "- (void)viewWillAppear:(BOOL)animated\n"
        "{\n"
        "    [super viewWillAppear:animated];\n"
        "    [self.jailbreakBtn.button setTitle:[self jailbreakButtonTitle] forState:UIControlStateNormal];\n"
        "}",
        "- (void)viewWillAppear:(BOOL)animated\n"
        "{\n"
        "    [super viewWillAppear:animated];\n"
        "    [self.jailbreakBtn.button setTitle:[self jailbreakButtonTitle] forState:UIControlStateNormal];\n"
        "    [self.adBannerView resumeRotation];\n"
        "    [self.adBannerView loadAdsIfNeeded];\n"
        "}\n\n"
        "- (void)viewDidDisappear:(BOOL)animated\n"
        "{\n"
        "    [super viewDidDisappear:animated];\n"
        "    [self.adBannerView pauseRotation];\n"
        "}",
        "[self.adBannerView resumeRotation]",
    )
    patch_file_once(
        main_vc,
        '    if ([action.identifier isEqualToString:@"settings"] || [action.identifier isEqualToString:@"credits"]) return YES;',
        '    if ([action.identifier isEqualToString:@"settings"] || [action.identifier isEqualToString:@"credits"] || [action.identifier isEqualToString:@"auto-renew"]) return YES;',
        '@"auto-renew"]) return YES',
    )


def patch_roothide_makefile(dopamine_root: Path, cfg: dict) -> None:
    mk = dopamine_root / "Application" / "Makefile"
    patch_file_once(
        mk,
        'plutil -replace CFBundleIdentifier -string "com.opa334.Dopamine-roothide"',
        f'plutil -replace CFBundleIdentifier -string "{cfg["bundle_id"]}"',
        cfg["bundle_id"],
    )


def main() -> int:
    ap = argparse.ArgumentParser(description="Apply Dopamine-S integration onto upstream Dopamine 3.0.13 (rootless or roothide)")
    ap.add_argument("--dopamine-dir", required=True, help="Path to upstream Dopamine checkout")
    ap.add_argument("--repo-root", required=True, help="Path to Dopamine-S repository root")
    ap.add_argument("--staticlib", required=True, help="Path to built libdopamine_renew.a (aarch64-apple-ios)")
    ap.add_argument("--variant", choices=["rootless", "roothide"], default="rootless", help="Target Dopamine variant")
    ap.add_argument("--release-tag", default=os.environ.get("DS_RELEASE_TAG", "v3.0.13-s13"), help="Release tag baked into DSReleaseTag")
    args = ap.parse_args()

    cfg = VARIANT_CONFIG[args.variant]
    dopamine_root = Path(args.dopamine_dir).resolve()
    repo_root = Path(args.repo_root).resolve()
    staticlib = Path(args.staticlib).resolve()

    if not staticlib.is_file():
        raise FileNotFoundError(f"Missing Rust staticlib: {staticlib}")

    delegates_dir = dopamine_root / "Application" / "Dopamine" / "App Delegates"
    deps_dir = dopamine_root / "Application" / "Dopamine" / "Dependencies"
    src_ios = repo_root / "ios" / "DopamineS"
    src_hdr = repo_root / "core" / "include" / "dopamine_renew.h"

    for fname in ["DORenewManager.h", "DORenewManager.m", "DORenewViewController.h", "DORenewViewController.m", "DOAdBannerView.h", "DOAdBannerView.m"]:
        shutil.copy2(src_ios / fname, delegates_dir / fname)
        print(f"[copied] {fname} -> {delegates_dir}")
    shutil.copy2(src_hdr, delegates_dir / "dopamine_renew.h")
    shutil.copy2(staticlib, deps_dir / "libdopamine_renew.a")
    print(f"[copied] libdopamine_renew.a -> {deps_dir}")

    release_tag = (args.release_tag or "v3.0.13-s13").strip()
    if not release_tag.startswith("v"):
        release_tag = "v3.0.13-s13"
    patch_info_plist(dopamine_root / "Application" / "Dopamine" / "Info.plist", cfg, release_tag)
    patch_pbxproj(dopamine_root / "Application" / "Dopamine.xcodeproj" / "project.pbxproj", cfg)
    patch_app_delegates_and_ui(dopamine_root)
    if args.variant == "roothide":
        patch_roothide_makefile(dopamine_root, cfg)
    print(f"[OK] Dopamine-S ({args.variant}) patch applied cleanly.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
