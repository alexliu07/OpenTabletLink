export type LanguageSetting = "system" | "en" | "zh-CN" | "zh-TW" | "ja";
export type ResolvedLocale = "en" | "zh-CN" | "zh-TW" | "ja";

const STORAGE_KEY = "otl_language_setting";

export const LANGUAGE_OPTIONS: { value: LanguageSetting; nativeLabel: string }[] = [
  { value: "system", nativeLabel: "Follow System" },
  { value: "en", nativeLabel: "English" },
  { value: "zh-CN", nativeLabel: "简体中文" },
  { value: "zh-TW", nativeLabel: "繁體中文" },
  { value: "ja", nativeLabel: "日本語" },
];

export function loadLanguageSetting(): LanguageSetting {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (
      saved === "system" ||
      saved === "en" ||
      saved === "zh-CN" ||
      saved === "zh-TW" ||
      saved === "ja"
    ) {
      return saved;
    }
  } catch {
    // ignore storage errors
  }
  return "system";
}

export function saveLanguageSetting(lang: LanguageSetting) {
  try {
    localStorage.setItem(STORAGE_KEY, lang);
  } catch {
    // ignore storage errors
  }
}

export function resolveLocale(setting: LanguageSetting): ResolvedLocale {
  if (setting !== "system") return setting;
  const candidates =
    typeof navigator !== "undefined"
      ? [...(navigator.languages || []), navigator.language].filter(Boolean)
      : ["en"];

  for (const raw of candidates) {
    const lc = raw.toLowerCase();
    if (lc.startsWith("ja")) return "ja";
    if (lc.startsWith("zh")) {
      if (
        lc.includes("hant") ||
        lc.includes("-tw") ||
        lc.includes("_tw") ||
        lc.includes("-hk") ||
        lc.includes("_hk") ||
        lc.includes("-mo") ||
        lc.includes("_mo")
      ) {
        return "zh-TW";
      }
      return "zh-CN";
    }
    if (lc.startsWith("en")) return "en";
  }
  return "en";
}

export interface Messages {
  followSystem: string;
  language: string;
  languageDesc: string;
  navConnect: string;
  navMonitors: string;
  navProfiles: string;
  navSettings: string;
  navDiagnostics: string;
  openPenTest: string;
  penTestTitle: string;
  pos: string;
  pressure: string;
  tilt: string;
  ready: string;
  clear: string;
  serverStatusLabel: string;
  online: string;
  error: string;
  waitingTablet: string;
  connectedTo: (name: string, mode: string) => string;
  wifiPairing: string;
  scanWithAndroid: string;
  newQr: string;
  expiresIn: (mmss: string) => string;
  expiredClickNewQr: string;
  generatingQr: string;
  lanLabel: string;
  noIpv4: string;
  certSha: string;
  usbCable: string;
  scanUsb: string;
  checkingAdb: string;
  tunnelActive: string;
  connectUsb: string;
  authorizeOnTablet: string;
  pairedDevices: (n: number) => string;
  resetCertPairings: string;
  noPairedYet: string;
  targetDisplayMapping: string;
  allDisplays: string;
  refresh: string;
  primary: string;
  offset: string;
  scale: string;
  rotation: string;
  penBackendTitle: string;
  penBackendDesc: string;
  syntheticRecommended: string;
  subpixelReady: string;
  standard: string;
  syntheticDesc: string;
  vmultiDriver: string;
  detected: string;
  notInstalled: string;
  vmultiDesc: string;
  pressureCurveTitle: string;
  pressureCurveDesc: string;
  osuReadyTitle: string;
  osuReadyDesc: string;
  linkQualityTitle: string;
  effectiveRate: string;
  intervalP50: string;
  intervalP95: string;
  stallsLabel: string;
  maxMs: (ms: number) => string;
  gradeExcellent: string;
  gradeGood: string;
  gradeFair: string;
  gradePoor: string;
  toastAllDisplays: string;
  toastDisplayN: (n: number) => string;
  toastBackendSwitched: (b: string) => string;
  toastDeviceRemoved: string;
  toastSecurityReset: string;
  activeAppLabel: string;
  noActiveApp: string;
  defaultProfileLabel: string;
  profilesTitle: string;
  profilesDesc: string;
  foregroundWindowTitle: string;
  matchedProfile: string;
  recentAppsLabel: string;
  noRecentApps: string;
  addForApp: string;
  newProfile: string;
  resetTemplates: string;
  templateBadge: string;
  customBadge: string;
  activeBadge: string;
  profileNameLabel: string;
  processNamesLabel: string;
  processNamesHint: string;
  titleContainsLabel: string;
  titleContainsPlaceholder: string;
  enabledLabel: string;
  shortcutsListTitle: string;
  addShortcut: string;
  shortcutLabelPlaceholder: string;
  noMainKey: string;
  recordKey: string;
  pressKeyNow: string;
  holdModeLabel: string;
  saveProfile: string;
  deleteProfile: string;
  selectOrCreateProfile: string;
  toastProfileSaved: (name: string) => string;
  toastProfileDeleted: string;
  toastTemplatesReset: string;
  globalStylusTitle: string;
  globalStylusSubtitle: string;
  perAppStylusTitle: string;
  perAppStylusSubtitle: string;
  stylusGroupPhysical: string;
  stylusGroupGestures: string;
  stylusSlots: Record<string, { title: string; hint: string }>;
  actionInheritGlobal: string;
  actionGeneralShortcut: string;
  actionAppShortcut: string;
  noAppShortcutsAvailable: string;
  generalShortcutLabels: Record<string, string>;
  actionShortcut: string;
  actionMouse: string;
  actionDisabled: string;
  mouseLeft: string;
  mouseRight: string;
  mouseMiddle: string;
  saveGlobalStylus: string;
  toastStylusSaved: string;
  hwSettingsTitle: string;
  hwSettingsDesc: string;
  hwEnableLabel: string;
  hwRecognizerLabel: string;
  hwNoRecognizer: string;
  hwAutoCommitLabel: string;
  hwPreviewBtn: string;
  hwTestInputPlaceholder: string;
  hwWriteHint: string;
  hwPasswordHint: string;
  hwRecognizing: string;
  hwCanvasPlaceholder: string;
  hwCommittedHint: (text: string) => string;
  hwDragHint: string;
  hwBackspace: string;
  hwEnter: string;
  hwClose: string;
}

const EN: Messages = {
  followSystem: "Follow System",
  language: "Language",
  languageDesc: "Defaults to your operating system language.",
  navConnect: "Connect & Pair",
  navMonitors: "Display Mapping",
  navProfiles: "App Shortcuts",
  navSettings: "Input & Backends",
  navDiagnostics: "Link Quality",
  openPenTest: "Open Pen Test Canvas",
  penTestTitle: "Pen Test Canvas",
  pos: "Pos",
  pressure: "Pressure",
  tilt: "Tilt",
  ready: "READY",
  clear: "Clear",
  serverStatusLabel: "Server",
  online: "Online",
  error: "Error",
  waitingTablet: "Waiting for tablet...",
  connectedTo: (name, mode) => `Connected: ${name} (${mode})`,
  wifiPairing: "Wi-Fi Pairing",
  scanWithAndroid: "Scan with OpenTabletLink Android app",
  newQr: "New QR",
  expiresIn: (mmss) => `Expires in ${mmss}`,
  expiredClickNewQr: "Expired — click New QR",
  generatingQr: "Generating QR...",
  lanLabel: "LAN",
  noIpv4: "No IPv4",
  certSha: "Cert SHA-256",
  usbCable: "USB Cable",
  scanUsb: "Scan USB",
  checkingAdb: "Checking USB devices...",
  tunnelActive: "Tunnel Active",
  connectUsb: "Connect USB",
  authorizeOnTablet: "Authorize on tablet",
  pairedDevices: (n) => `Paired Devices (${n})`,
  resetCertPairings: "Reset Cert & Pairings",
  noPairedYet: "No devices paired yet.",
  targetDisplayMapping: "Target Display Mapping",
  allDisplays: "All Displays",
  refresh: "Refresh",
  primary: "Primary",
  offset: "Offset",
  scale: "Scale",
  rotation: "Rotation",
  penBackendTitle: "Windows Pen Injection Backend",
  penBackendDesc:
    "Synthetic Pointer API is driverless with sub-pixel precision; vmulti is optional for legacy apps.",
  syntheticRecommended: "Synthetic Pointer API (Recommended)",
  subpixelReady: "Sub-pixel Ready",
  standard: "Standard",
  syntheticDesc:
    "Windows native driverless pen input with 1024-level pressure, tilt & hover.",
  vmultiDriver: "vmulti Virtual HID Driver",
  detected: "Detected",
  notInstalled: "Not Installed",
  vmultiDesc: "Uses installed vmulti kernel virtual HID driver (Report ID 0x05).",
  pressureCurveTitle: "Server Pressure Curve",
  pressureCurveDesc: "Adjust global pressure response (50% firmer — 300% lighter)",
  osuReadyTitle: "osu! Gaming Mode (Raw Input) Ready",
  osuReadyDesc:
    "When Gaming Mode is enabled on the Android tablet, coordinates map 1:1 directly to absolute mouse input with zero cursor smoothing.",
  linkQualityTitle: "Live Link Quality & Stall Meter",
  effectiveRate: "Effective Rate",
  intervalP50: "Interval p50",
  intervalP95: "Interval p95",
  stallsLabel: "Stalls (>=60ms)",
  maxMs: (ms) => `max ${ms} ms`,
  gradeExcellent: "EXCELLENT",
  gradeGood: "GOOD",
  gradeFair: "FAIR",
  gradePoor: "POOR",
  toastAllDisplays: "Mapped to All Displays",
  toastDisplayN: (n) => `Mapped to Display ${n}`,
  toastBackendSwitched: (b) => `Pen backend switched to ${b}`,
  toastDeviceRemoved: "Paired device removed",
  toastSecurityReset: "Certificate regenerated & all pairings cleared",
  activeAppLabel: "Foreground",
  noActiveApp: "Waiting for window...",
  defaultProfileLabel: "Default Shortcuts",
  profilesTitle: "Per-App Shortcut Profiles",
  profilesDesc: "Monitor the foreground Windows app and customize app-specific shortcut decks.",
  foregroundWindowTitle: "Live Foreground Window",
  matchedProfile: "Matched Profile",
  recentAppsLabel: "Recently Detected Apps",
  noRecentApps: "Switch to other Windows apps to capture their process names automatically.",
  addForApp: "Add Profile",
  newProfile: "New App",
  resetTemplates: "Reset Templates",
  templateBadge: "Template",
  customBadge: "Custom",
  activeBadge: "ACTIVE",
  profileNameLabel: "Profile Name",
  processNamesLabel: "Target Executables (comma-separated)",
  processNamesHint: "e.g. photoshop.exe, clipstudiopaint.exe",
  titleContainsLabel: "Window Title Filter (optional)",
  titleContainsPlaceholder: "Leave empty to match any window of this app",
  enabledLabel: "Enabled",
  shortcutsListTitle: "Shortcut Buttons",
  addShortcut: "Add Button",
  shortcutLabelPlaceholder: "Label",
  noMainKey: "(Modifier only)",
  recordKey: "Record",
  pressKeyNow: "Press key...",
  holdModeLabel: "Hold",
  saveProfile: "Save Profile",
  deleteProfile: "Delete",
  selectOrCreateProfile: "Select a profile on the left or create a new app profile.",
  toastProfileSaved: (name) => `Saved profile: ${name}`,
  toastProfileDeleted: "App profile deleted",
  toastTemplatesReset: "Built-in templates restored",
  globalStylusTitle: "Global Stylus Buttons",
  globalStylusSubtitle: "Default pen button actions used across all apps unless overridden.",
  perAppStylusTitle: "App-Specific Stylus Buttons",
  perAppStylusSubtitle: "Override global pen button slots while this app is in the foreground.",
  stylusGroupPhysical: "Physical Buttons & Tail",
  stylusGroupGestures: "Barrel Touch Gestures",
  stylusSlots: {
    primary_button: { title: "Side Button 1", hint: "Primary side button" },
    secondary_button: { title: "Side Button 2", hint: "Secondary side button" },
    tail_eraser: { title: "Tail Eraser", hint: "Flip-pen hardware eraser" },
    double_tap: { title: "Double-Tap", hint: "Focus Pen Pro / Huawei / Honor" },
    pinch: { title: "Pinch / Squeeze", hint: "Xiaomi Focus Pen Pro" },
    slide_up: { title: "Slide Up", hint: "Xiaomi Focus Pen Pro" },
    slide_down: { title: "Slide Down", hint: "Xiaomi Focus Pen Pro" },
  },
  actionInheritGlobal: "Inherit Global",
  actionGeneralShortcut: "General Shortcut",
  actionAppShortcut: "App Shortcut",
  noAppShortcutsAvailable: "Add shortcuts to this app above first",
  generalShortcutLabels: {
    esc: "Esc",
    shift: "Shift (Hold)",
    copy: "Copy",
    paste: "Paste",
    cut: "Cut",
    save: "Save",
    undo: "Undo",
    redo: "Redo",
    pen: "Pen",
    eraser: "Eraser",
  },
  actionShortcut: "Custom Shortcut",
  actionMouse: "Mouse Button",
  actionDisabled: "Disabled",
  mouseLeft: "Left Click",
  mouseRight: "Right Click",
  mouseMiddle: "Middle Click",
  saveGlobalStylus: "Save Global Stylus Buttons",
  toastStylusSaved: "Global stylus button bindings saved",
  hwSettingsTitle: "Floating Handwriting Input Pad",
  hwSettingsDesc:
    "Automatically opens a compact handwriting pad below the focused text box when tapped with your stylus (Windows native Ink recognizer).",
  hwEnableLabel: "Auto-open handwriting pad on stylus tap",
  hwRecognizerLabel: "Handwriting Recognition Language",
  hwNoRecognizer: "No Windows handwriting language pack detected",
  hwAutoCommitLabel: "Auto-commit pause delay",
  hwPreviewBtn: "Test Handwriting Pad",
  hwTestInputPlaceholder: "Click here to test handwriting input...",
  hwWriteHint: "Write below — auto-commits on pause",
  hwPasswordHint: "Password field — write below",
  hwRecognizing: "Recognizing...",
  hwCanvasPlaceholder: "Handwrite here (click other candidates above to replace)",
  hwCommittedHint: (text) => `Inserted "${text}" — keep writing or tap another candidate to replace`,
  hwDragHint: "Drag to reposition",
  hwBackspace: "Backspace",
  hwEnter: "Enter",
  hwClose: "Hide pad",
};

const ZH_CN: Messages = {
  followSystem: "跟随系统",
  language: "界面语言",
  languageDesc: "默认自动跟随操作系统语言，切换后立即生效。",
  navConnect: "连接与配对",
  navMonitors: "显示器映射",
  navProfiles: "应用快捷键",
  navSettings: "输入与设置",
  navDiagnostics: "链路质量",
  openPenTest: "打开压感测试画板",
  penTestTitle: "压感测试画板",
  pos: "位置",
  pressure: "压感",
  tilt: "倾斜",
  ready: "就绪",
  clear: "清空",
  serverStatusLabel: "服务状态",
  online: "运行中",
  error: "异常",
  waitingTablet: "等待平板连接...",
  connectedTo: (name, mode) => `已连接：${name} (${mode})`,
  wifiPairing: "Wi-Fi 配对",
  scanWithAndroid: "使用 OpenTabletLink 安卓端扫描二维码",
  newQr: "刷新二维码",
  expiresIn: (mmss) => `${mmss} 后过期`,
  expiredClickNewQr: "已过期 — 请点击刷新二维码",
  generatingQr: "正在生成二维码...",
  lanLabel: "局域网",
  noIpv4: "无 IPv4 地址",
  certSha: "证书指纹",
  usbCable: "USB 数据线",
  scanUsb: "扫描 USB",
  checkingAdb: "正在检测 USB 设备...",
  tunnelActive: "USB 通道已连接",
  connectUsb: "连接 USB",
  authorizeOnTablet: "请在平板上允许调试",
  pairedDevices: (n) => `已配对设备 (${n})`,
  resetCertPairings: "重置证书与配对",
  noPairedYet: "暂无已配对设备。",
  targetDisplayMapping: "目标显示器映射",
  allDisplays: "全部显示器",
  refresh: "刷新",
  primary: "主屏幕",
  offset: "偏移",
  scale: "缩放",
  rotation: "旋转",
  penBackendTitle: "Windows 笔输入后端",
  penBackendDesc:
    "Synthetic Pointer API 免驱动且支持亚像素精度；vmulti 为可选兼容驱动。",
  syntheticRecommended: "Synthetic Pointer API（推荐）",
  subpixelReady: "亚像素就绪",
  standard: "标准模式",
  syntheticDesc: "Windows 原生免驱动笔输入，支持 1024 级压感、倾斜与悬停。",
  vmultiDriver: "vmulti 虚拟 HID 驱动",
  detected: "已检测到",
  notInstalled: "未安装",
  vmultiDesc: "使用已安装的 vmulti 内核虚拟 HID 驱动（兼容模式）。",
  pressureCurveTitle: "全局压感灵敏度",
  pressureCurveDesc: "调节全局压感曲线（50% 偏硬 — 300% 偏轻）",
  osuReadyTitle: "osu! 游戏模式（Raw Input）已就绪",
  osuReadyDesc:
    "在安卓平板切换为游戏模式后，坐标将直接 1:1 映射为无平滑绝对鼠标输入。",
  linkQualityTitle: "实时链路质量与卡顿监测",
  effectiveRate: "实际回报率",
  intervalP50: "中位间隔 (p50)",
  intervalP95: "高分位间隔 (p95)",
  stallsLabel: "卡顿次数 (>=60ms)",
  maxMs: (ms) => `最大 ${ms} ms`,
  gradeExcellent: "极佳",
  gradeGood: "良好",
  gradeFair: "一般",
  gradePoor: "较差",
  toastAllDisplays: "已映射到全部显示器",
  toastDisplayN: (n) => `已映射到显示器 ${n}`,
  toastBackendSwitched: (b) => `笔注入后端已切换为 ${b}`,
  toastDeviceRemoved: "已移除该配对设备",
  toastSecurityReset: "已重新生成证书并清除所有配对",
  activeAppLabel: "当前前台",
  noActiveApp: "等待切换窗口...",
  defaultProfileLabel: "默认快捷键",
  profilesTitle: "应用专属快捷键配置",
  profilesDesc: "实时监听 Windows 前台窗口，为不同软件编辑或新增专属快捷键模板。",
  foregroundWindowTitle: "实时前台窗口监听",
  matchedProfile: "当前命中预设",
  recentAppsLabel: "近期检测到的程序",
  noRecentApps: "切换到其他 Windows 程序后会自动记录其进程名，方便一键绑定。",
  addForApp: "为此程序建配置",
  newProfile: "新增应用",
  resetTemplates: "恢复内置模板",
  templateBadge: "模板",
  customBadge: "自定义",
  activeBadge: "生效中",
  profileNameLabel: "配置名称",
  processNamesLabel: "目标进程名（逗号分隔）",
  processNamesHint: "例如：photoshop.exe, clipstudiopaint.exe",
  titleContainsLabel: "窗口标题包含（可选）",
  titleContainsPlaceholder: "留空则匹配该程序的所有窗口",
  enabledLabel: "启用此配置",
  shortcutsListTitle: "快捷键列表",
  addShortcut: "添加按键",
  shortcutLabelPlaceholder: "按键名称",
  noMainKey: "（仅修饰键）",
  recordKey: "录制按键",
  pressKeyNow: "请按下按键...",
  holdModeLabel: "按住模式",
  saveProfile: "保存配置",
  deleteProfile: "删除",
  selectOrCreateProfile: "请在左侧选择一个模板，或点击「新增应用」创建配置。",
  toastProfileSaved: (name) => `已保存配置：${name}`,
  toastProfileDeleted: "已删除该应用配置",
  toastTemplatesReset: "已恢复内置应用模板",
  globalStylusTitle: "全局触控笔按键",
  globalStylusSubtitle: "所有应用的默认触控笔按键映射（可为不同平板笔预留多组按键槽位）。",
  perAppStylusTitle: "本应用专属触控笔按键",
  perAppStylusSubtitle: "在此应用位于前台时覆盖全局触控笔按键（默认跟随全局）。",
  stylusGroupPhysical: "实体按键与笔尾",
  stylusGroupGestures: "笔身触控手势",
  stylusSlots: {
    primary_button: { title: "侧键 1", hint: "主侧键" },
    secondary_button: { title: "侧键 2", hint: "副侧键" },
    tail_eraser: { title: "笔尾橡皮", hint: "翻转笔尾硬件橡皮" },
    double_tap: { title: "双击笔身", hint: "小米焦点笔 Pro / 华为 / 荣耀" },
    pinch: { title: "轻捏笔身", hint: "小米焦点笔 Pro" },
    slide_up: { title: "笔身上滑", hint: "小米焦点笔 Pro" },
    slide_down: { title: "笔身下滑", hint: "小米焦点笔 Pro" },
  },
  actionInheritGlobal: "跟随全局",
  actionGeneralShortcut: "通用快捷键",
  actionAppShortcut: "本应用已配置的快捷键",
  noAppShortcutsAvailable: "请先在上方为此应用添加快捷键",
  generalShortcutLabels: {
    esc: "Esc",
    shift: "Shift（按住）",
    copy: "复制",
    paste: "粘贴",
    cut: "剪切",
    save: "保存",
    undo: "撤销",
    redo: "重做",
    pen: "笔",
    eraser: "橡皮",
  },
  actionShortcut: "自定义快捷键",
  actionMouse: "鼠标按键",
  actionDisabled: "禁用",
  mouseLeft: "鼠标左键",
  mouseRight: "鼠标右键",
  mouseMiddle: "鼠标中键",
  saveGlobalStylus: "保存全局触控笔按键",
  toastStylusSaved: "已保存全局触控笔按键设置",
  hwSettingsTitle: "悬浮手写输入板",
  hwSettingsDesc:
    "使用触控笔点进电脑输入框时，自动在输入框下方弹出手写板，调用 Windows 原生手写引擎识别并自动上屏。",
  hwEnableLabel: "触控笔点击输入框时自动弹出写字板",
  hwRecognizerLabel: "手写识别语言",
  hwNoRecognizer: "未检测到 Windows 手写语言包",
  hwAutoCommitLabel: "停笔自动上屏延迟",
  hwPreviewBtn: "打开写字板测试",
  hwTestInputPlaceholder: "可在此输入框内测试手写识别上屏...",
  hwWriteHint: "在下方手写，停笔自动上屏",
  hwPasswordHint: "密码框 — 在下方手写",
  hwRecognizing: "正在识别...",
  hwCanvasPlaceholder: "在此手写文字（停笔自动输入第 1 候选，点上方其他候选可替换）",
  hwCommittedHint: (text) => `已输入「${text}」— 可继续书写，或点击上方其他候选词替换`,
  hwDragHint: "拖动移动写字板",
  hwBackspace: "退格",
  hwEnter: "回车",
  hwClose: "关闭写字板",
};

const ZH_TW: Messages = {
  followSystem: "跟隨系統",
  language: "介面語言",
  languageDesc: "預設自動跟隨作業系統語言，切換後立即生效。",
  navConnect: "連線與配對",
  navMonitors: "顯示器對應",
  navProfiles: "應用快捷鍵",
  navSettings: "輸入與設定",
  navDiagnostics: "連線品質",
  openPenTest: "開啟壓感測試畫板",
  penTestTitle: "壓感測試畫板",
  pos: "位置",
  pressure: "壓感",
  tilt: "傾斜",
  ready: "就緒",
  clear: "清除",
  serverStatusLabel: "服務狀態",
  online: "執行中",
  error: "異常",
  waitingTablet: "等待平板連線...",
  connectedTo: (name, mode) => `已連線：${name} (${mode})`,
  wifiPairing: "Wi-Fi 配對",
  scanWithAndroid: "使用 OpenTabletLink Android 端掃描 QR Code",
  newQr: "重新產生 QR",
  expiresIn: (mmss) => `${mmss} 後過期`,
  expiredClickNewQr: "已過期 — 請點擊重新產生 QR",
  generatingQr: "正在產生 QR Code...",
  lanLabel: "區域網路",
  noIpv4: "無 IPv4 位址",
  certSha: "憑證指紋",
  usbCable: "USB 傳輸線",
  scanUsb: "掃描 USB",
  checkingAdb: "正在偵測 USB 裝置...",
  tunnelActive: "USB 通道已啟用",
  connectUsb: "連線 USB",
  authorizeOnTablet: "請在平板上允許偵錯",
  pairedDevices: (n) => `已配對裝置 (${n})`,
  resetCertPairings: "重設憑證與配對",
  noPairedYet: "尚無已配對裝置。",
  targetDisplayMapping: "目標顯示器對應",
  allDisplays: "全部顯示器",
  refresh: "重新整理",
  primary: "主螢幕",
  offset: "位移",
  scale: "縮放",
  rotation: "旋轉",
  penBackendTitle: "Windows 筆輸入後端",
  penBackendDesc:
    "Synthetic Pointer API 免驅動且支援次像素精度；vmulti 為可選相容驅動。",
  syntheticRecommended: "Synthetic Pointer API（推薦）",
  subpixelReady: "次像素就緒",
  standard: "標準模式",
  syntheticDesc: "Windows 原生免驅動筆輸入，支援 1024 階壓感、傾斜與懸浮。",
  vmultiDriver: "vmulti 虛擬 HID 驅動",
  detected: "已偵測到",
  notInstalled: "未安裝",
  vmultiDesc: "使用已安裝的 vmulti 核心虛擬 HID 驅動（相容模式）。",
  pressureCurveTitle: "全域壓感靈敏度",
  pressureCurveDesc: "調整全域壓感曲線（50% 較硬 — 300% 較輕）",
  osuReadyTitle: "osu! 遊戲模式（Raw Input）已就緒",
  osuReadyDesc:
    "在 Android 平板切換為遊戲模式後，座標將直接 1:1 對應為無平滑絕對滑鼠輸入。",
  linkQualityTitle: "即時連線品質與卡頓監測",
  effectiveRate: "實際回報率",
  intervalP50: "中位間隔 (p50)",
  intervalP95: "高分位間隔 (p95)",
  stallsLabel: "卡頓次數 (>=60ms)",
  maxMs: (ms) => `最大 ${ms} ms`,
  gradeExcellent: "極佳",
  gradeGood: "良好",
  gradeFair: "普通",
  gradePoor: "較差",
  toastAllDisplays: "已對應至全部顯示器",
  toastDisplayN: (n) => `已對應至顯示器 ${n}`,
  toastBackendSwitched: (b) => `筆輸入後端已切換為 ${b}`,
  toastDeviceRemoved: "已移除此配對裝置",
  toastSecurityReset: "已重新產生憑證並清除所有配對",
  activeAppLabel: "目前前景",
  noActiveApp: "等待切換視窗...",
  defaultProfileLabel: "預設快捷鍵",
  profilesTitle: "應用程式專屬快捷鍵設定",
  profilesDesc: "即時監聽 Windows 前景視窗，為不同軟體編輯或新增專屬快捷鍵範本。",
  foregroundWindowTitle: "即時前景視窗監聽",
  matchedProfile: "目前命中設定",
  recentAppsLabel: "近期偵測到的程式",
  noRecentApps: "切換到其他 Windows 程式後會自動記錄其處理程序名稱。",
  addForApp: "建立設定",
  newProfile: "新增應用",
  resetTemplates: "還原內建範本",
  templateBadge: "範本",
  customBadge: "自訂",
  activeBadge: "生效中",
  profileNameLabel: "設定名稱",
  processNamesLabel: "目標執行檔名（逗號分隔）",
  processNamesHint: "例如：photoshop.exe, clipstudiopaint.exe",
  titleContainsLabel: "視窗標題包含（選填）",
  titleContainsPlaceholder: "留空則符合該程式所有視窗",
  enabledLabel: "啟用此設定",
  shortcutsListTitle: "快捷鍵列表",
  addShortcut: "新增按鍵",
  shortcutLabelPlaceholder: "按鍵名稱",
  noMainKey: "（僅修飾鍵）",
  recordKey: "錄製按鍵",
  pressKeyNow: "請按下按鍵...",
  holdModeLabel: "按住模式",
  saveProfile: "儲存設定",
  deleteProfile: "刪除",
  selectOrCreateProfile: "請在左側選擇一個範本，或點擊「新增應用」建立設定。",
  toastProfileSaved: (name) => `已儲存設定：${name}`,
  toastProfileDeleted: "已刪除此應用設定",
  toastTemplatesReset: "已還原內建範本",
  globalStylusTitle: "全域觸控筆按鍵",
  globalStylusSubtitle: "所有應用程式的預設觸控筆按鍵對應（為不同平板筆預留多組槽位）。",
  perAppStylusTitle: "此應用專屬觸控筆按鍵",
  perAppStylusSubtitle: "此應用位於前景時覆蓋全域觸控筆按鍵（預設跟隨全域）。",
  stylusGroupPhysical: "實體按鍵與筆尾",
  stylusGroupGestures: "筆身觸控手勢",
  stylusSlots: {
    primary_button: { title: "側鍵 1", hint: "主側鍵" },
    secondary_button: { title: "側鍵 2", hint: "副側鍵" },
    tail_eraser: { title: "筆尾橡皮", hint: "翻轉筆尾硬體橡皮" },
    double_tap: { title: "雙擊筆身", hint: "小米焦點筆 Pro / 華為 / 榮耀" },
    pinch: { title: "輕捏筆身", hint: "小米焦點筆 Pro" },
    slide_up: { title: "筆身上滑", hint: "小米焦點筆 Pro" },
    slide_down: { title: "筆身下滑", hint: "小米焦點筆 Pro" },
  },
  actionInheritGlobal: "跟隨全域",
  actionGeneralShortcut: "通用快捷鍵",
  actionAppShortcut: "此應用已設定的快捷鍵",
  noAppShortcutsAvailable: "請先在上方為此應用新增快捷鍵",
  generalShortcutLabels: {
    esc: "Esc",
    shift: "Shift（按住）",
    copy: "複製",
    paste: "貼上",
    cut: "剪下",
    save: "儲存",
    undo: "復原",
    redo: "重做",
    pen: "筆",
    eraser: "橡皮擦",
  },
  actionShortcut: "自訂快捷鍵",
  actionMouse: "滑鼠按鍵",
  actionDisabled: "停用",
  mouseLeft: "滑鼠左鍵",
  mouseRight: "滑鼠右鍵",
  mouseMiddle: "滑鼠中鍵",
  saveGlobalStylus: "儲存全域觸控筆按鍵",
  toastStylusSaved: "已儲存全域觸控筆按鍵設定",
  hwSettingsTitle: "懸浮手寫輸入板",
  hwSettingsDesc:
    "使用觸控筆點擊電腦輸入框時，自動在輸入框下方彈出手寫板，呼叫 Windows 原生手寫引擎辨識並自動輸入。",
  hwEnableLabel: "觸控筆點擊輸入框時自動彈出寫字板",
  hwRecognizerLabel: "手寫辨識語言",
  hwNoRecognizer: "未偵測到 Windows 手寫語言套件",
  hwAutoCommitLabel: "停筆自動輸入延遲",
  hwPreviewBtn: "開啟寫字板測試",
  hwTestInputPlaceholder: "可在此輸入框測試手寫辨識輸入...",
  hwWriteHint: "在下方手寫，停筆自動輸入",
  hwPasswordHint: "密碼欄 — 在下方手寫",
  hwRecognizing: "正在辨識...",
  hwCanvasPlaceholder: "在此手寫文字（停筆自動輸入第 1 候選，點上方其他候選可替換）",
  hwCommittedHint: (text) => `已輸入「${text}」— 可繼續書寫，或點擊上方其他候選詞替換`,
  hwDragHint: "拖曳移動寫字板",
  hwBackspace: "退格",
  hwEnter: "Enter",
  hwClose: "關閉寫字板",
};

const JA: Messages = {
  followSystem: "システムに従う",
  language: "言語",
  languageDesc: "デフォルトでOSの言語設定に従います。",
  navConnect: "接続とペアリング",
  navMonitors: "ディスプレイ設定",
  navProfiles: "アプリ別ショートカット",
  navSettings: "入力と設定",
  navDiagnostics: "接続品質",
  openPenTest: "ペンテストキャンバスを開く",
  penTestTitle: "ペンテストキャンバス",
  pos: "座標",
  pressure: "筆圧",
  tilt: "傾き",
  ready: "待機中",
  clear: "クリア",
  serverStatusLabel: "サーバー",
  online: "稼働中",
  error: "エラー",
  waitingTablet: "タブレット待機中...",
  connectedTo: (name, mode) => `接続中: ${name} (${mode})`,
  wifiPairing: "Wi-Fi ペアリング",
  scanWithAndroid: "OpenTabletLink AndroidアプリでQRコードをスキャン",
  newQr: "QRを更新",
  expiresIn: (mmss) => `残り ${mmss}`,
  expiredClickNewQr: "期限切れ — QRを更新してください",
  generatingQr: "QRコード生成中...",
  lanLabel: "LAN",
  noIpv4: "IPv4なし",
  certSha: "証明書フィンガープリント",
  usbCable: "USB ケーブル",
  scanUsb: "USBを再スキャン",
  checkingAdb: "USBデバイスを確認中...",
  tunnelActive: "USB接続済み",
  connectUsb: "USB接続",
  authorizeOnTablet: "タブレット側で許可してください",
  pairedDevices: (n) => `ペアリング済みデバイス (${n})`,
  resetCertPairings: "証明書とペアリングをリセット",
  noPairedYet: "ペアリング済みのデバイスはありません。",
  targetDisplayMapping: "出力先ディスプレイ",
  allDisplays: "すべてのディスプレイ",
  refresh: "更新",
  primary: "メイン",
  offset: "位置",
  scale: "拡大率",
  rotation: "回転",
  penBackendTitle: "Windows ペン入力バックエンド",
  penBackendDesc:
    "Synthetic Pointer APIはドライバ不要でサブピクセル精度に対応。vmultiは互換用オプションです。",
  syntheticRecommended: "Synthetic Pointer API（推奨）",
  subpixelReady: "サブピクセル対応",
  standard: "標準",
  syntheticDesc: "ドライバ不要のWindows標準ペン入力。1024段階筆圧・傾き・ホバー対応。",
  vmultiDriver: "vmulti 仮想HIDドライバ",
  detected: "検出済み",
  notInstalled: "未インストール",
  vmultiDesc: "インストール済みのvmulti仮想HIDドライバを使用します。",
  pressureCurveTitle: "筆圧感度カーブ",
  pressureCurveDesc: "全体の筆圧レスポンスを調整（50% 硬め 〜 300% 軽め）",
  osuReadyTitle: "osu! ゲーミングモード（Raw Input）対応",
  osuReadyDesc:
    "タブレット側でゲーミングモードを有効にすると、カーソル補間なしの1:1絶対座標マウス入力に切り替わります。",
  linkQualityTitle: "リアルタイム接続品質・遅延モニター",
  effectiveRate: "実効レポートレート",
  intervalP50: "間隔 p50",
  intervalP95: "間隔 p95",
  stallsLabel: "遅延スパイク (>=60ms)",
  maxMs: (ms) => `最大 ${ms} ms`,
  gradeExcellent: "最高",
  gradeGood: "良好",
  gradeFair: "普通",
  gradePoor: "不安定",
  toastAllDisplays: "すべてのディスプレイに設定しました",
  toastDisplayN: (n) => `ディスプレイ ${n} に設定しました`,
  toastBackendSwitched: (b) => `ペンバックエンドを ${b} に切り替えました`,
  toastDeviceRemoved: "ペアリング済みデバイスを削除しました",
  toastSecurityReset: "証明書を再生成し、すべてのペアリングを解除しました",
  activeAppLabel: "前面アプリ",
  noActiveApp: "ウィンドウ待機中...",
  defaultProfileLabel: "デフォルト設定",
  profilesTitle: "アプリ別ショートカット設定",
  profilesDesc: "Windowsの前面ウィンドウを監視し、アプリごとの専用ショートカットを編集・追加します。",
  foregroundWindowTitle: "前面ウィンドウ監視（リアルタイム）",
  matchedProfile: "適用中のプロファイル",
  recentAppsLabel: "最近検出したアプリ",
  noRecentApps: "他のWindowsアプリへ切り替えると実行ファイル名が自動記録されます。",
  addForApp: "プロファイル作成",
  newProfile: "新規追加",
  resetTemplates: "テンプレート初期化",
  templateBadge: "テンプレート",
  customBadge: "カスタム",
  activeBadge: "適用中",
  profileNameLabel: "プロファイル名",
  processNamesLabel: "対象プロセス名（カンマ区切り）",
  processNamesHint: "例: photoshop.exe, clipstudiopaint.exe",
  titleContainsLabel: "ウィンドウタイトル一致（任意）",
  titleContainsPlaceholder: "空欄の場合は対象アプリのすべてのウィンドウに一致",
  enabledLabel: "有効",
  shortcutsListTitle: "ショートカットボタン",
  addShortcut: "ボタン追加",
  shortcutLabelPlaceholder: "表示名",
  noMainKey: "（修飾キーのみ）",
  recordKey: "キー記録",
  pressKeyNow: "キーを押してください...",
  holdModeLabel: "長押し",
  saveProfile: "保存",
  deleteProfile: "削除",
  selectOrCreateProfile: "左からプロファイルを選択するか、新規追加してください。",
  toastProfileSaved: (name) => `プロファイルを保存しました: ${name}`,
  toastProfileDeleted: "プロファイルを削除しました",
  toastTemplatesReset: "内蔵テンプレートを復元しました",
  globalStylusTitle: "グローバルスタイラスボタン",
  globalStylusSubtitle: "すべてのアプリに適用される既定のペンボタン割り当て（複数スロット対応）。",
  perAppStylusTitle: "アプリ専用スタイラスボタン",
  perAppStylusSubtitle: "このアプリが前面にあるときのみグローバル設定を上書きします。",
  stylusGroupPhysical: "物理ボタン・テール",
  stylusGroupGestures: "ペン軸タッチジェスチャー",
  stylusSlots: {
    primary_button: { title: "サイドボタン 1", hint: "主サイドボタン" },
    secondary_button: { title: "サイドボタン 2", hint: "副サイドボタン" },
    tail_eraser: { title: "テール消しゴム", hint: "ハードウェア消しゴム" },
    double_tap: { title: "ダブルタップ", hint: "Focus Pen Pro / Huawei / Honor" },
    pinch: { title: "ピンチ / 軽く握る", hint: "Xiaomi Focus Pen Pro" },
    slide_up: { title: "上スライド", hint: "Xiaomi Focus Pen Pro" },
    slide_down: { title: "下スライド", hint: "Xiaomi Focus Pen Pro" },
  },
  actionInheritGlobal: "グローバルに従う",
  actionGeneralShortcut: "汎用ショートカット",
  actionAppShortcut: "このアプリのショートカット",
  noAppShortcutsAvailable: "先に上のリストへショートカットを追加してください",
  generalShortcutLabels: {
    esc: "Esc",
    shift: "Shift（長押し）",
    copy: "コピー",
    paste: "貼付",
    cut: "切取",
    save: "保存",
    undo: "戻す",
    redo: "やり直し",
    pen: "ペン",
    eraser: "消しゴム",
  },
  actionShortcut: "カスタムショートカット",
  actionMouse: "マウスボタン",
  actionDisabled: "無効",
  mouseLeft: "左クリック",
  mouseRight: "右クリック",
  mouseMiddle: "中クリック",
  saveGlobalStylus: "グローバル設定を保存",
  toastStylusSaved: "グローバルスタイラスボタン設定を保存しました",
  hwSettingsTitle: "フローティング手書き入力パッド",
  hwSettingsDesc:
    "スタイラスで入力欄をタップすると、直下に手書きパッドを自動表示し、Windows標準の手書き認識で文字入力します。",
  hwEnableLabel: "スタイラスで入力欄タップ時に自動表示",
  hwRecognizerLabel: "手書き認識言語",
  hwNoRecognizer: "Windows手書き認識パックが見つかりません",
  hwAutoCommitLabel: "自動確定までの待機時間",
  hwPreviewBtn: "手書きパッドをテスト",
  hwTestInputPlaceholder: "ここで手書き入力をテストできます...",
  hwWriteHint: "下に手書きすると自動確定されます",
  hwPasswordHint: "パスワード欄 — 下に手書き",
  hwRecognizing: "認識中...",
  hwCanvasPlaceholder: "ここに手書き（自動確定後も上の候補タップで置換可能）",
  hwCommittedHint: (text) => `「${text}」を入力済 — 続けて書くか上の候補で置換`,
  hwDragHint: "ドラッグして移動",
  hwBackspace: "Backspace",
  hwEnter: "Enter",
  hwClose: "閉じる",
};

const DICTIONARIES: Record<ResolvedLocale, Messages> = {
  en: EN,
  "zh-CN": ZH_CN,
  "zh-TW": ZH_TW,
  ja: JA,
};

export function getMessages(setting: LanguageSetting): Messages {
  return DICTIONARIES[resolveLocale(setting)];
}
