# 目标能力清单

一个普通新 app 常用的安卓能力，LutinRS 有没有、测没测过、先补哪个。这不是规范，
只是现状和优先级；新增能力后改一行即可。核对基准：提交 2f89a66。

状态：

- **已有且测过**：有运行时证据，并写明在哪测的。“模拟器”指 `.github/workflows/android-emulator.yml`
  在 x86_64 API 35 模拟器上的回执（`tools/validation/check-*.sh`、`tools/validation/art/check-*.sh`
  里的 `lutinrs_*=verified` / `LutinRS verified ...` 标记），只在 PR 上跑；“主机”指 `cargo test`。
- **已有未上真机**：代码在，但只编译过或只有零星主机测试，没有运行时回执。
- **缺失**：没有现成入口（能用 `raw::Env` 自己调 JNI 不算有）。

**没有任何一项在真机上测过。** 设备范围见 README 的 Devices（已定：出厂 Android 15 + 内核 6.6+）。分层、命名、错误、特性计划见 [architecture.md](architecture.md)。

优先级是“AI 做一个普通新 app 时多常用到”：P0 几乎每个 app 都要，P1 常见，P2 特定类型 app。

另外要注意：`ui` 层（`ui_app!`、`ui::Ui::*`）目前**没有任何模拟器运行**，CI 只跑 `examples/runnable`
（直接用 `raw` / `native`）和若干测试夹具。下表里“底层已测”的能力，其 `ui::Ui` 入口仍算未上真机。

## 界面与交互

| 能力 | 状态 | 入口 | 证据 | 优先级 |
|---|---|---|---|---|
| 声明式界面、按钮、列表、画布 | 已有未上真机 | `ui::App` `ui::Node` `ui_app!` | 主机：`src/ui.rs` 少量测试；无模拟器 | P0 |
| 文本输入、键盘类型 | 已有未上真机 | `ui::Node::edit` `ui::Node::input_type` | 无运行时证据 | P0 |
| 生命周期、配置变化（旋转、语言） | 已有且测过（native 入口） | `ui::App::pause` `ui::App::configuration_changed` `native::NativeActivityHandler` | 模拟器：`check-native-core-emulator.sh`（启动、退出码、保存状态）、`check-emulator-callback.sh`（Activity 替换） | P0 |
| 返回键、预测性返回 | 已有且测过（底层） | `ui::App::back` `raw::android::AppBackRegistration` | 模拟器：`art/check-predictive-gesture.sh` | P0 |
| 边到边、系统栏 insets（target 35 强制边到边） | 已有且测过（读取） | `ui` 根节点自动避让；`raw` 读 WindowInsets | 模拟器：`lutinrs_borrowed_window_insets` | P0 |
| 深色模式 | 已有未上真机 | `ui::Ui::dark_mode` | 无 | P1 |
| 字体缩放、dp/sp | 已有未上真机 | `ui::Ui::font_scale` `ui::Ui::sp_to_dp` | 无 | P1 |
| 本地化（应用语言、字符串资源） | 已有且测过（读取） | `raw::Env::app_selected_locales` `raw::Env::app_string_resource` | 模拟器：runnable 回执 | P1 |
| 无障碍（内容描述） | 已有未上真机 | `ui::Node::description` | 无；TalkBack 未测 | P1 |
| 触感反馈 | 已有且测过（能力查询） | `ui::Ui::haptic` | 模拟器：`lutinrs_haptic_effect_support` | P2 |
| 桌面小部件、快捷方式、快捷设置 Tile | 缺失 | — | — | P2 |
| WebView | 缺失 | — | — | P1 |
| 地图 | 缺失（需第三方 SDK） | — | — | P2 |

## 权限、通知、后台

| 能力 | 状态 | 入口 | 证据 | 优先级 |
|---|---|---|---|---|
| 运行时权限 | 已有且测过（底层） | `ui::Ui::request_permission` `ui::App::permission` `raw::Env::self_permission` | 模拟器：`lutinrs_permission_full_code`、相册权限回执 | P0 |
| 通知（发、替换、取消、点击） | 已有且测过（底层） | `ui::Ui::notify` `ui::Ui::notifier` | 模拟器：`art/check-notification-ledger.sh` | P0 |
| 后台线程任务、进度、取消 | 已有且测过 | `task::Task` | 主机：`src/task.rs` 7 个测试 | P0 |
| 前台服务 | 已有未上真机 | `ui::Ui::start_foreground` `ui::foreground::Session` | 无 | P1 |
| 定时任务调度（WorkManager / JobScheduler 等价物） | 缺失（只能查询已有 job 的等待原因） | `raw::Env::app_job_pending_reason` | — | P1 |
| 闹钟、精确定时（AlarmManager） | 缺失 | — | — | P1 |
| 开机自启（BOOT_COMPLETED） | 缺失（可用 `manifest_class` 自己声明接收器） | — | — | P2 |
| 推送（FCM） | 缺失（依赖 Google Play 服务） | — | — | P2 |

## 文件、存储、分享

| 能力 | 状态 | 入口 | 证据 | 优先级 |
|---|---|---|---|---|
| 选择文件、打开文档、目录树 | 已有且测过（底层） | `ui::Ui::open_document` `ui::App::document` `raw::Env::stage_selected_document_import` | 模拟器：`art/check-system-document-tree.sh`（真 DocumentsUI）、`art/check-persisted-document.sh` | P0 |
| 另存为（CREATE_DOCUMENT） | 已有且测过（底层） | `ui::Ui::export_document` `raw::Env::write_created_document` | 模拟器：`lutinrs_document_file_range_save` | P0 |
| 系统照片选择器（Photo Picker） | 缺失 | — | — | P0 |
| 相册读取、部分访问、缩略图、保存到相册 | 已有且测过 | `raw::Env::visible_visual_media_page` `raw::Env::publish_gallery_image` | 模拟器：`art/check-photo-reselection.sh`、`art/check-photo-owner.sh`、`art/check-gallery-sharesheet.sh` | P1 |
| 私有文件、原子保存 | 已有且测过 | `ui::Ui::files_dir` `native::AtomicAppFile` | 模拟器：runnable 原子发布回执 | P0 |
| 键值偏好 | 已有且测过（底层） | `ui::Ui::preference` `raw::android::AppPreferences` | 模拟器：runnable “app-private preferences” | P0 |
| 数据库 | 缺失（可直接用 rusqlite 等 crate） | — | — | P1 |
| 剪贴板 | 已有且测过（底层） | `ui::Ui::try_copy` `ui::Ui::paste` | 模拟器：`lutinrs_clipboard_*` | P0 |
| 分享出去 | 已有且测过（图片）；文本未测 | `ui::Ui::share_text` `raw::Env::publish_gallery_image` | 模拟器：`art/check-gallery-sharesheet.sh` | P0 |
| 接收分享、文本选择菜单 | 已有且测过（图片） | `ui::Ui::incoming_text` `raw::android::IncomingImageShare` | 模拟器：`lutinrs_incoming_image_result` | P1 |
| 打开其他 app、深链接、Intent 读取 | 部分：能读 Intent、用别的 app 打开文件；无 https 应用链接声明 | `raw::Env::activity_intent` `ui::Ui::open_shared_file` | 模拟器：runnable Intent 回执 | P1 |

## 网络

| 能力 | 状态 | 入口 | 证据 | 优先级 |
|---|---|---|---|---|
| 网络状态、变化 | 已有且测过（底层） | `network::current` `network::watch` | 模拟器：`art/check-network-delivery.sh` | P0 |
| 通用 HTTP 客户端（任意方法、请求头、鉴权、下载） | **缺失**：只有文本/JSON POST（不能带请求头）和 GET 检测 | `network::post_https` `network::check_https` | 无运行时证据 | P0 |
| TLS | 已有未上真机 | `tls::connect` `tls::accept` | 主机：`src/tls` 3 个测试（含无 close_notify 时报 UnexpectedEof） | P1 |
| 网络诊断、VPN、抓包、root | 已有未上真机（VPN 入口）；UDP 部分已测 | `native::net_probe` `native::tun_relay` `ui::Ui::start_vpn` `native::root` | 模拟器：UDP 回执；VPN 无 | P2 |

## 媒体与硬件

| 能力 | 状态 | 入口 | 证据 | 优先级 |
|---|---|---|---|---|
| 图片解码、编码、显示 | 已有且测过 | `native::NativeImageDecoder` `ui::Picture` | 模拟器：runnable PNG/JPEG/WebP/GIF 回执 | P0 |
| 音频播放（PCM） | 已有且测过 | `audio::open_output` `audio::play_pcm16` | 模拟器：runnable AAudio 回执；主机：`src/audio` | P1 |
| 播放普通媒体文件（MP3、MP4 等） | 缺失（只有 AAC/H.264 解码） | — | — | P1 |
| 录音 | 已有未上真机 | `audio::VoiceInput` | 无 | P1 |
| 音频焦点、通话路由 | 已有且测过 | `raw::android::AppAudioFocusRequest` | 模拟器：`art/check-live-audio-focus.sh` | P1 |
| 编解码、MP4 读写、剪辑 | 已有且测过（AAC、AVC 部分） | `native::decode_aac_pcm16` `native::AvcPreview` `native::AvcMp4Muxer` | 模拟器：runnable 回执 | P2 |
| 相机录像 | 已有未上真机 | `native::CameraRecording` | 无（模拟器只测元数据） | P1 |
| 拍照、预览 | 缺失 | — | — | P1 |
| 相机元数据 | 已有且测过 | `native::CameraMetadataRef` | 模拟器：`lutinrs_camera_*` | P2 |
| 传感器 | 已有且测过 | `native::AppMotionSensors` | 模拟器：`art/check-proximity.sh`、runnable 运动回执 | P2 |
| 定位 | 缺失 | — | — | P1 |
| 生物识别 | 缺失 | — | — | P1 |
| 蓝牙、NFC、USB | 缺失 | — | — | P2 |
| 电话、VoIP | 已有且测过 | `telecom` `raw::android::VoipEndpointList` | 模拟器：`art/check-voip-endpoints.sh`、`art/check-binding-probe.sh` | P2 |
| EGL、Vulkan、整窗自绘 | 已有且测过 | `native::NativeActivityHandler` `native::NativeVulkanInstance` | 模拟器：runnable 回执 | P2 |
| 温控、性能提示 | 已有且测过 | `native::NativeThermalMonitor` `native::AppPerformanceHintSession` | 模拟器：`art/check-thermal-callback.sh`、ADPF 回执 | P2 |

## 不在范围内

- 应用内更新、应用内购买：Google Play 专有库，不做。
- 应用商店上架流程、签名密钥管理：由开发者自己处理。

## 最该先补的缺口（P0）

1. 通用 HTTP 客户端（请求头、方法、鉴权、流式下载）。
2. 系统照片选择器。
3. `ui` 层的模拟器回执：用 `cargo lutinrs new` 生成的 app 跑一遍界面、权限、通知、文件选择。
4. 真机证据：任何一项都还没有。

## 社区 crate 对比

| crate | 覆盖 | 与 LutinRS 的关系 |
|---|---|---|
| [ndk](https://docs.rs/ndk) / ndk-sys 0.9 | NDK C API 绑定：asset、audio、media、hardware_buffer、looper、native_window、bitmap、font、sync 等 | 同一层；LutinRS 不依赖它，自己声明并用 NDK 头文件核对 |
| [android-activity](https://docs.rs/android-activity) 0.6 | NativeActivity / GameActivity 胶水、生命周期、输入、主循环（winit 用它） | LutinRS 有自己的 `ui_app!` / `rust_native_activity!` 入口；`examples/runnable` 演示与它共存 |
| [jni](https://docs.rs/jni) 0.22 | 通用 JNI 绑定，调用 Java 要自己写类名和签名 | LutinRS 的 `raw` 自己实现 JNI；`runtime` 特性保留 jni-rs 适配作对比 |
| Robius：robius-open、robius-authentication、robius-directories、robius-android-env | 跨平台小功能：打开 URI、生物识别（Android 用 BiometricPrompt，API 28+）、应用目录、取 JavaVM | 覆盖了 LutinRS 缺的生物识别；粒度是单功能、跨平台，没有界面和后台服务 |

结论：社区 crate 各管一层或一个功能，没有一个覆盖“界面 + 权限 + 通知 + 文件 + 后台 + 网络”整套；
LutinRS 的空缺（定位、生物识别、HTTP、照片选择器）可以参考 Robius 的做法补。
