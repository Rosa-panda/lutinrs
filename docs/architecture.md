# 顶层设计

LutinRS 是给 AI 调用的安卓通用库，目标设备是**出厂 Android 15（API 35）且内核 6.6+**。
本文是所有新代码要遵守的骨架：分层、命名、错误、线程、特性、新增能力的步骤。
能力现状和优先级见 [capabilities.md](capabilities.md)；这里不重复。

标“计划”的部分还没做：本地 AI 正在做大功能，等它合并后按这里的顺序改。
**新代码现在就按“目标”写**，以后就不用再改名。

**验收标准**：一个没见过 LutinRS 的 AI，能很快找到接口、一次用对、下一个应用直接复用，
不用重写底层。下面每条规则都为这个服务；和它冲突时以它为准。

**门槛按能力分开写**：出厂 Android 15 + 内核 6.6 是整体目标，不是每个接口的实际要求。
每个能力在文档注释和 `docs/capabilities.md` 里分别写清三样：最低 API 等级、最低内核版本
（只在用到内核特性时写，如 `MFD_NOEXEC_SEAL` 要 Linux 6.3）、要哪个权限或清单键。
设备达不到时返回“设备不支持”错误，写明缺的是哪一项，不做降级路径。

## 1. 分层

| 层 | 模块 | 放什么 | 现有例子 |
|---|---|---|---|
| 生成层（主机也能跑） | `spec` `dex` `binding`，crate 根的 `interface` `manifest_class` | 校验 JNI 描述符，生成回调类的 DEX，加载并注册 | `src/spec.rs` `src/dex.rs` `src/binding.rs` `src/preferences_listener_dex.rs` |
| `raw` | `raw::Env` `raw::Vm` `raw::Error`，`raw::android::*` | JNI ABI，以及按**一个 Java 类/服务**做的薄封装；`unsafe` 集中在这里 | `src/raw/notifications.rs`（NotificationManager）、`src/raw/clipboard.rs`、`src/raw/documents.rs`（SAF） |
| `native` | `native::*` | NDK C API 和内核调用（AImageDecoder、AAudio、ASensor、memfd、socket） | `src/native/image_decode.rs` `src/native/sealed_memory.rs` `src/native/sensors.rs`，子目录 `src/native/tun_relay/` `src/native/root/` `src/native/net_probe/` |
| 面向 AI 的公共层 | `ui` `task` `network` `tls` `audio` `history` `telecom` | 安全 API：无裸指针、无 `unsafe`，异步结果走 `ui::App` 回调或 `task::Task` | `src/ui.rs` `src/task.rs` `src/network.rs` `src/tls/mod.rs` `src/audio/mod.rs` |
| 工具 | `tools/lutinrs` `tools/api` `tools/validation` | 生成项目、打 APK、远程操作界面；`cargo api` 查条目；模拟器验收 | `tools/lutinrs/src/ui_apk.rs` `tools/api/src/index.rs` |

依赖方向只能向下：公共层 → `native` → `raw` → 生成层。

- `native` 只为拿 JNI 句柄才用 `raw`（`src/native/activity.rs` 用 `raw::Env`/`raw::Vm`，
  `src/native/atomic_file.rs` 用 `raw::android::AssetRegion`）。
- `raw`、`native` 不得引用公共层类型。现有例外是 `ui` 的安卓实现：`src/raw/widgets.rs`、
  `src/raw/widget_*.rs`、`src/raw/ui_services.rs`、`src/raw/vpn_android.rs` 物理上在 `raw/`
  （`src/ui.rs` 用 `#[path]` 引入一部分），逻辑上属于 `ui`。计划把它们挪到 `src/ui/android/`，不改行为。
- `network` 的安卓实现在 `src/raw/network_web.rs` `src/raw/network_tls.rs`，`tls` 的在
  `src/raw/tls_engine.rs`，同上属于各自的公共模块。
- `ui` 的安卓实现与主机实现之间只有一条缝：crate 内的 `Platform` trait（`src/ui.rs`）。
  安卓实现是 `src/raw/widgets.rs` 的 `impl Platform for Frame`，主机测试用假的实现。

新代码放哪：调 Java 类 → `src/raw/<能力>.rs`；调 NDK/内核 → `src/native/<能力>.rs`；
AI 直接用的入口 → 公共层（`ui::Ui` 方法、`ui::App` 回调或模块函数），内部转调前两层。

## 2. 命名

规则（新代码照写，旧名按下表计划改）：

1. 类型名 = 安卓类的简单名，NDK 去掉 `A` 前缀：`AudioRecord`、`ImageDecoder`（AImageDecoder）、
   `SharedPreferences`、`NotificationManager`。
2. 方法名 = Java 方法的 snake_case；getter 去掉 `get`，保留 `set_` `is_`：
   `getFilesDir` → `files_dir`，`setKeepScreenOn` → `set_keep_screen_on`，`isNightModeActive` → `is_night_mode_active`。
3. 发 Intent 的方法用 action 名：`ACTION_OPEN_DOCUMENT` → `open_document`，`ACTION_CREATE_DOCUMENT` → `create_document`。
4. `ui::App` 回调 = 安卓回调去掉 `on`：`onResume` → `resume`，`onRequestPermissionsResult` → `request_permissions_result`。
5. 常量用安卓原名：权限字符串叫 `RECORD_AUDIO`、`POST_NOTIFICATIONS`。
6. 安卓没有对应物的保留描述性名字（`ui::Node`、`task::Task`、`native::LocalTime`），
   加 `#[doc(alias = "最接近的安卓名")]`，`cargo api` 会搜到。
7. 改名时旧名留一个版本：`#[deprecated(note = "renamed to create_document")]` 的转发函数，
   新名加 `#[doc(alias = "旧名")]`。编译器警告会直接告诉 AI 新名字。

改名计划（**计划，未做**）：

| 现名 | 计划名 | 对应安卓 API |
|---|---|---|
| `ui::Ui::export_document` | `ui::Ui::create_document` | `ACTION_CREATE_DOCUMENT` |
| `ui::Ui::open_shared_file` | `ui::Ui::view_file` | `ACTION_VIEW` |
| `ui::Ui::share_text` | `ui::Ui::send_text` | `ACTION_SEND` |
| `ui::Ui::request_vpn` | `ui::Ui::prepare_vpn` | `VpnService.prepare` |
| `ui::Ui::start_foreground` / `ui::Ui::stop_foreground` | `start_foreground_service` / `stop_foreground_service` | `Context.startForegroundService` |
| `ui::Ui::permission_granted` | `ui::Ui::check_self_permission` | `Context.checkSelfPermission` |
| `ui::Ui::request_permission` | `ui::Ui::request_permissions(&[&str])` | `Activity.requestPermissions` |
| `ui::App::permission` | `ui::App::request_permissions_result` | `onRequestPermissionsResult` |
| `ui::App::init` | `ui::App::create` | `onCreate` |
| `ui::App::click(id: i32, ..)` | `ui::App::click(id: ui::Id, ..)` | `OnClickListener.onClick`；回调直接给 `Id` |
| `ui::Ui::preference` / `ui::Ui::set_preference` | `ui::Ui::shared_preferences()` 的 `get_string` / `edit().put_string` | `SharedPreferences` |
| `raw::android::AppPreferences` | `raw::android::SharedPreferences` | 同上 |
| `ui::Ui::copy` + `ui::Ui::try_copy` | 合成 `ui::Ui::set_primary_clip`（返回 `Result`） | `ClipboardManager.setPrimaryClip` |
| `ui::Ui::paste` | `ui::Ui::primary_clip_text` | `ClipboardManager.getPrimaryClip` |
| `ui::Ui::haptic` | `ui::Ui::perform_haptic_feedback` | `View.performHapticFeedback` |
| `ui::Ui::keep_screen_on` | `ui::Ui::set_keep_screen_on` | `View.setKeepScreenOn` |
| `ui::Ui::keep_behind_visible` | `ui::Ui::set_translucent` | `Activity.setTranslucent` |
| `ui::Ui::dark_mode` | `ui::Ui::is_night_mode_active` | `Configuration.isNightModeActive` |
| `ui::Ui::width_dp` | `ui::Ui::screen_width_dp` | `Configuration.screenWidthDp` |
| `ui::Ui::installed_apps` / `ui::InstalledApp` | `ui::Ui::installed_packages` / `ui::PackageInfo` | `PackageManager.getInstalledPackages` |
| `ui::Ui::app_icon` | `ui::Ui::application_icon` | `PackageManager.getApplicationIcon` |
| `ui::Ui::shared_storage` / `ui::Ui::request_shared_storage` | `external_storage_directory` / `request_manage_external_storage` | `Environment.getExternalStorageDirectory`、`MANAGE_EXTERNAL_STORAGE` |
| `ui::Ui::incoming_text` / `ui::Ui::return_text` | `process_text_intent` / `set_process_text_result` | `ACTION_PROCESS_TEXT` |
| `ui::Notifier` / `ui::Ui::notifier` / `ui::Ui::cancel_notification` | `ui::NotificationManager` / `notification_manager()` / `.cancel(id)` | `NotificationManager` |
| `ui::Picture` | `ui::Bitmap` | `android.graphics.Bitmap` |
| `audio::VoiceInput` | `audio::AudioInputStream`（与 `audio::AudioOutputStream` 成对） | AAudio 输入流 |
| `native::NativeImageDecoder`（9 个构造） | `native::ImageDecoder::new(source, options)` | `AImageDecoder` |
| `native::AppMotionSensors`（每种传感器一个 `open_*`） | `native::SensorManager::open(SensorType)` | `ASensorManager` |
| `native::AtomicAppFile`（11 个 `begin*`） | `native::AtomicFile` + 选项结构体 | `android.util.AtomicFile` |
| `network::current` / `network::watch` | `network::active_network` / `network::register_default_network_callback` | `ConnectivityManager` |

同一功能多个入口的也一起收：文档读取的 `raw::Env::stage_selected_document_import`、
`stage_selected_document_pipe_import`、`stage_selected_document_slice`、`read_selected_document_slice`
及其 `_with_*` 变体，收成一个入口 + 选项结构体。

## 3. 错误模型

现状（调查）：

- crate 根 `Error`：DEX 生成的参数错误（`src/lib.rs`）。
- `raw::Error`：JNI 层一个 49 个变体的平铺枚举（`src/raw.rs`）。
- 约 100 个按能力的枚举：`network::Error`、`native::ImageDecodeError`、`native::MediaCodecError`、
  `audio::AudioError`、`native::root::RootError`、`native::NativeActivityError` 等，多数包一层
  `Jni(raw::Error)`。
- 约 250 个公开函数返回 `io::Result`（文件、socket、memfd）。设备不支持用
  `io::ErrorKind::Unsupported` + 类型化负载表示：`native::StrictMemfdUnavailable`，用
  `native::StrictMemfdUnavailable::find` 取出（`src/native/sealed_memory.rs`）。
- `ui::Ui` 约 20 个方法返回 `bool`（“请求已发出”），失败原因只进日志。
- `ui::Ui::try_copy` 返回 `Result<(), String>`；`task::TaskLost` 表示工作线程 panic。
- 问题：`network::Error::Unsupported` 实际表示“不在安卓 Activity 里”，不是设备不支持；
  `bool` 和 `String` 无法 match。

规则（新代码照写）：

1. 每个能力一个 `<能力>Error`，`#[non_exhaustive]`，实现 `Display` 和 `std::error::Error`，
   JNI 失败包成 `Jni(raw::Error)`。返回 `io::Result` 的保持 `io::Error`，但负载要类型化。
2. 设备缺能力单独一个变体，与参数错误分开。不写降级路径：

   ```rust
   #[non_exhaustive]
   #[derive(Debug)]
   pub enum PhotoPickerError {
       /// 设备缺这个能力。`requires` 写清需要什么，如 "Android 15 (API 35)"。
       DeviceUnsupported { requires: &'static str },
       /// 参数不对；Display 说明要改成什么。
       InvalidArgument(&'static str),
       /// 未声明或未授予的 manifest 权限名。
       Permission(&'static str),
       WrongThread,
       Canceled,
       /// Java 异常：类名和消息。
       Platform(String),
       Jni(crate::raw::Error),
   }
   ```

   返回 `io::Result` 的函数照 `StrictMemfdUnavailable` 做：`ErrorKind::Unsupported` + 负载类型 + `find`。
3. `Display` 写给 AI 的改法，不写现象。好例子：`network::Error::WrongThread` 的
   “Run inspect_tls, check_https or post_https on a worker thread, not the Android UI thread”。
4. `bool` 只用于“已发出、结果在回调里”。改名时（第 2 节）`ui::Ui` 的请求方法改返回
   `Result<(), UiError>`，把现在只写日志的原因交给调用方。
5. panic 不跨 JNI 边界：回调入口用 `catch_unwind`（`src/raw/widget_actions.rs` 等）；用户回调 panic
   只让那一个操作失败（例：`native::tun_relay::RelayHost` 回调 panic 只让那条流失败）。

## 4. 生命周期与线程

- **UI 线程**：`ui::App` 的所有回调都在安卓主 Looper 上。`ui::Ui<'a>` 借用当前 Activity，不是
  `Send`，不能带出回调。阻塞操作（`network::post_https` 等）在主线程上返回 `WrongThread`。
- **工作线程**：`task::Task::spawn(ui.waker(), |ctx| ..)` 起一个名为 `lutin-task` 的 std 线程。
  `ctx.progress(v)` 只保留最新值；`ctx.canceled()` / `ctx.cancel_flag()` 由闭包自己检查。
  丢弃 `Task` = 请求取消并丢弃结果；`Task::take(&mut slot)` 在 `App::wake` 里取结果；
  闭包 panic 得到 `task::TaskLost`。
- **唤醒**：`task::Waker` 可 Clone、`Send + Sync`，不持有 Activity；同一轮的多次 `wake` 合并，
  间隔至少 16 ms。`App::wake` 只在前台运行，暂停期间的唤醒在 resume 时送达。
  主机上用 `task::Waker::disconnected()` 跑应用逻辑。
- **能跨线程**：`ui::Notifier`（比 Activity 活得久）、`task::Waker`。**不能跨线程**：`ui::Ui`、
  `raw::Env`、`audio::VoiceInput`（在读数据的线程里创建、读、丢弃）。
- **JNI attach**：`raw::Vm::with_attached_env` 只在需要时 attach、只 detach 自己 attach 的线程；
  `raw::Vm::with_current_env` 从不 attach。不要缓存 `raw::Env`；跨调用保留的引用用
  `raw::VmGlobalInstance`。`raw::android::MainThread` 是“正在主 Looper 上”的证明。
- **Activity 重建**：`cargo lutinrs apk` 在清单里声明所有能处理的 `configChanges`
  （`tools/lutinrs/src/ui_apk.rs`），旋转、语言、深色模式不重建，只调 `App::configuration_changed`。
  真重建（进程被杀或未列出的变化）会用 `Default` 新建 App（`raw::android::UiHost` 要求
  `App + Default`），内存状态丢失：要持久的数据写文件或偏好。进行中的系统请求在 `save_state`
  里只保留请求码，中断后提示用户重试。
- **比 Activity 长的工作**：前台服务用进程级 `static` 的 `ui::foreground::Session`，重建后
  `attach`；任务的迟到完成通知送给最新的 UI。
- **整窗自绘**：`native::NativeActivityHandler` + `rust_native_activity!` 代替 `ui_app!`，
  回调同样在主线程，`save_state` 只存字节。

## 5. Cargo 特性（计划）

现状：`default = ["media-codec", "socket-io", "vulkan"]`，另有 `runtime`（jni-rs 适配）。
生成的 app 用 `default-features = false`（`tools/lutinrs/starter/manifest.toml`）。
`cargo api` 已会显示条目需要的特性（`tools/api/src/index.rs`）。

计划的特性（按能力分组，行数是现在的规模）：

| 特性 | 模块 | 规模 |
|---|---|---|
| 总在（无特性） | `task` `history`、`raw` 的 JNI 核心、生成层、`native` 的文件/时间/Looper 基础 | — |
| `ui`（默认） | `ui`、`src/raw/widget*.rs`、`src/raw/ui_services.rs` | 约 1.4 万行 |
| `network`（默认） | `network`、`tls`、`src/raw/network_*.rs` | 约 2 千行 |
| `audio`（默认） | `audio` | 约 5 千行 |
| `media-codec`（已有） | AAC/AVC/MP4、`native::CameraRecording`、YUV | 约 6 千行以上 |
| `camera` | `src/native/camera_*.rs` 元数据与规划 | 约 4.5 千行 |
| `graphics` | EGL、SurfaceControl、HardwareBuffer、Choreographer；`vulkan`（已有）挂在它下面 | — |
| `socket-io`（已有，改名 `net-tools`） | `native::net_probe`、网络接口、数据报时间戳 | 约 2 千行 |
| `vpn` | `ui::vpn`、`src/raw/vpn*.rs`、`native::tun_relay`；依赖 `net-tools` | 约 6 千行 |
| `root` | `native::root`；依赖 `net-tools` | 约 2.7 千行 |
| `telecom` | `telecom`、`src/raw/voip*.rs` | 约 3.8 千行 |
| `body-review` | `native::body_review` | 约 400 行 |

默认集 = 普通 app 用得到的：`ui` `network` `audio`。生成的 app 改为用默认集，按需加其他。

迁移顺序（每步一个 PR，CI 编译 `--no-default-features`、每个特性单独、`--all-features`）：

1. 只加特性名，不加 `cfg`（空别名），文档和 `cargo api` 先能显示。
2. 叶子模块先上 `cfg`：`root`、`body-review`、`telecom`（没人依赖它们）。
3. `vpn`；`socket-io` 改名 `net-tools`（旧名留作别名一个版本）。
4. `camera`、`graphics`（`vulkan` 挂到 `graphics` 下）。
5. `audio`、`network`。
6. 最后 `ui`（要先把 `src/raw/widget*.rs` 挪进 `src/ui/android/`，见第 1 节）。
7. 生成模板、examples、CI 的 `min_sdk_version` / `--min-api` 从 26 改到 35，删掉 API < 35 的分支。

## 6. 新增一个能力的步骤

样板：`src/raw/haptic_support.rs` + `examples/runnable/src/haptic_support_fixture.rs`
+ `docs/native-haptic-support.md`。

1. **代码**：Java 类 → `src/raw/<能力>.rs`，在 `src/raw/android.rs` 里 `pub use`；NDK →
   `src/native/<能力>.rs`，在 `src/native/mod.rs` 里 `pub use`。按第 2 节起名，按第 3 节写错误。
   只写 API 35+ 的路径，缺能力返回 `DeviceUnsupported`。
2. **公共入口**：AI 用的方法加在 `ui::Ui` 上（`Platform` 加方法，主机给默认实现，
   `src/raw/widgets.rs` 给安卓实现）；异步结果加 `ui::App` 回调；后台能力给模块函数，在
   worker 上调用。
3. **需要 Java 回调时**不写 Java，用 Rust 生成 DEX：
   - 单方法监听器：`src/raw/widgets.rs` 的 `Jni::listener`（例：`dev.lutinrs.ui.Press` 实现
     `View$OnClickListener`）。
   - 可复用的回调类：仿 `src/preferences_listener_dex.rs`，写 `*_spec` 和
     `raw::Env::bind_*_class`，内部调 `binding::bind_embedded`。
   - 清单里要声明的组件（Service、Receiver）：`manifest_class` / `private_app_service_class`，
     并在 `tools/lutinrs/src/ui_apk.rs` 加清单条目和 `[package.metadata.android]` 的开关。
4. **文档注释**：第一句写用途；写这个能力自己的门槛（API 等级、需要时写内核版本）、权限、Cargo.toml 键；`#[doc(alias = "安卓名")]`；
   一个 20 行以内的 `no_run` 例子（`cargo api` 会显示）。只写事实，不写劝告。
5. **主机测试**：同文件 `#[cfg(test)]`，覆盖参数校验和错误分类；`ui` 用假的 `Platform`。
   跑 `cargo test --workspace --all-features`。
6. **模拟器证据**：在 `examples/runnable/src/<能力>_fixture.rs` 打 `LutinRS verified <做了什么>`
   日志，并在 `tools/validation/check-native-core-emulator.sh` 或
   `tools/validation/check-emulator-callback.sh` 里精确匹配；需要 Java 端驱动的放
   `tools/validation/art/check-*.sh`，输出 `lutinrs_<能力>=verified`。
7. **索引**：`AGENTS.md` 任务表加一行（测试会核对路径精确存在）；常用的加进 `llms.txt`；
   `docs/capabilities.md` 改对应行的状态和证据。
8. **特性**：特性落地后（第 5 节），新模块放在所属能力的特性下。

## 7. 相关文档

- [capabilities.md](capabilities.md)：有什么、测过什么、先补什么（P0：HTTP 客户端、照片选择器、
  `ui` 层模拟器回执、真机证据）。
- [AGENTS.md](../AGENTS.md)、[llms.txt](../llms.txt)：给 AI 的入口和索引。
- [rust-ui.md](rust-ui.md)：`ui` 的用法细节。
- 生成层的不变量不变：DEX 只从随 app 打包的声明生成，回调路径上不做类加载，Rust panic 不跨
  JNI。细节在 `src/binding.rs`、`src/dex.rs` 的文档注释里。
