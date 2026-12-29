# 桌面前端动效与分类显示顺序

## 复现

Windows、Dot 云、Codex 云使用相同提交、ui/package-lock.json（v3）和独立的 node_modules。在仓库根目录使用 Node 24 和 npm 11，云端验证版本为 24.22.3 与 11.19.1。无需全局安装任何 UI 包。

安装运行 `npm --prefix ui ci`。构建运行 `npm --prefix ui run build`。Windows PowerShell 如限制 npm.ps1，可把 npm 写成 npm.cmd。检查依赖运行 `npm --prefix ui ls --all`。不要覆盖锁文件、跨系统复制 node_modules 或跳过 peer 检查。

前端构建仅生成 ui/dist。完整交互验证需要已有 Tauri 环境与测试项目库，或在 Chromium 中使用模拟 IPC。单独打开网页无法访问原生数据。三端执行相同检查，分别记录结果。

1. 在项目库搜索和清空搜索，确认可见计数与结果一致。用 1010 组数据检查表格行没有新增动画。
2. 点分类框旁的 ⇅，拖动一个类别或用上下按钮、Alt 加方向键调整顺序。聚焦类别名称后按空格拾取，方向键移动，再按空格放下。原选项值保持不变。恢复默认，检查七类和四个其他视图。排序只保留在当前页面组件内。
3. 双击项目，检查标题及路径入场。点击改类别并取消，核对按钮和表单的展开、收起过渡。点复制路径，将结果粘贴到空白文本框核对。禁用剪贴板时应提示手动复制。返回核对筛选。
4. 打开系统减少动态效果，重复前述步骤。计数、标题和按钮应直接更新。Windows 还需单独验证 WebView2 原生拖放与剪贴板权限。

## 依赖边界

- [Motion](https://github.com/motiondivision/motion) 15.0.3 用 motion/mini 为详情文字及改类别面板提供 180 ms 过渡。单按钮与展开表单切换后从左上锚点平移、缩放和淡入，不测量布局。
- [NumberFlow](https://github.com/barvian/number-flow) 0.6.2 仅用 number-flow/lite 的 formatToData 生成一个结果计数的数位键。按小数位位置对齐新旧值，固定 1ch 宽度，以 CSS 沿纵轴滚动并交叉淡化 200 ms。完整滚轮组件会读取宽度和位置，因此未装 @number-flow/react。
- [dnd kit](https://github.com/clauderic/dnd-kit) sortable 10.0.0 使用 arrayMove 处理七类显示排序，core 6.3.1 与 utilities 3.2.2 同锁。仅在弹窗打开时挂载 DndContext 和 SortableContext。PointerSensor 与 KeyboardSensor 驱动七个 useSortable 类别，几何测量限于小型拖放交互，不注册表格行，不修改分类归属或表格数据。
- [Magic UI](https://github.com/magicuidesign/magicui/tree/d5042d92418bbddde0cb4e89fa968b1927f10b84) 仅引入 MIT RippleButton。上游 apps/www/registry/magicui/ripple-button.tsx 对应 blob 9a323a2238b9529930423766b3661a20e3c6655f，apps/www/public/r/ripple-button.json 对应 blob 3d7137c35993036c617168f4ae55b3c8810eaa52。见 [本地组件](../ui/src/vendor/magicui/)及 [MIT 许可](../licenses/npm/magicui/LICENSE.md)。将 cn 和 Tailwind 改为普通 CSS，固定中心并限制单波纹，去掉点击位置测量。详情复制使用 Clipboard API。
- [Bézier Easing](https://github.com/gre/bezier-easing) 3.2.0 为 Motion 提供缓动函数，同时一次采样生成 CSS linear()，不支持时 CSS 回退到 ease-out。
- 新增动画仅改变 transform 和 opacity，响应 prefers-reduced-motion。新增 npm 包与传递依赖许可见[许可清单](../licenses/npm/ui-motion-licenses.md)。许可文件由现有 licenses 目录收集规则覆盖。打包脚本中 NPM-DEPENDENCIES.json 的固定包名列表仍需发行时单独核对。

## 暂不纳入

- [Liquid Glass React](https://github.com/rdev/liquid-glass-react) 1.1.1 发布包要求 React 和 React DOM 至少 19，项目为 18.3.1。鼠标移动更新、几何测量与位移滤镜不符合本次限制。保留原 RC2 玻璃。
- [Animate UI](https://github.com/imskyleen/animate-ui) 4c99063f 和 [React Bits](https://github.com/DavidHDev/react-bits) 4069ce9d 仓库许可含 Commons Clause 的销售限制。本次未引入代码。@animate-ui/react 2.5.2 还要求 React 19。未用同名非官方包代替。
