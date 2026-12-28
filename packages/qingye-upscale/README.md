# 青野视频超分

面向 Windows 10 / 11 的 Direct3D 11 实时空间超分模块。青野投屏和单文件导出工具共用同一个着色器。独立工具只处理用户打开的本地文件，投屏不需要启动导出程序。

## 想把已有视频另存为 2K 或 4K

1. 双击「青野视频超分.exe」，选择源视频，在文件选择窗口选择 2K 或 4K，点「开始导出」。把文件拖到程序图标默认导出 2K。
2. 同目录生成「原文件名.2K.mp4」或「原文件名.4K.mp4」。同名时自动编号，进度窗口可取消。请为高码率输出预留磁盘空间。
3. 横屏输出 2560 × 1440 或 3840 × 2160。竖屏交换宽高，其他比例居中留边。保留源时间戳和帧率，不插帧。

需要 D3D11 显卡和 Windows 媒体组件。首选 SDR、方形像素、H.264 的 MP4 输入。其他容器和解码格式取决于系统。保留首路 AAC 音频，也可以没有音轨。其他音频格式、非方形像素和中途改变尺寸的文件会报错。导出不保留其他轨道、字幕或 HDR 元数据。输出为 H.264 MP4，2K 和 4K 目标码率分别为 32 和 64 Mbps。可用尺寸与帧率由系统编码器决定。

命令行指定尚不存在的目标 MP4，等待进程退出后读取结果。返回码 0 表示成功，1 表示失败，2 表示用户取消。

```powershell
& ".\青野视频超分.exe" "D:\视频\输入.mp4" "D:\视频\输出.mp4" 2k | Out-Host
```

## 想直接看手机画面

在[青野投屏](../qingye-cast)选择「自动超分」，移开鼠标让全屏工具栏收起。竖屏中的横向视频若在正中，可选择「放大中间视频」。处理尺寸与窗口实际能显示的像素数分开标注。2K 显示器选择 4K 会先处理大图再缩小，通常优先选自动。

## 处理路径

实时模式由 CPU 接收、校验和重排压缩包，硬件解码器输出 NV12 纹理。视频处理器在 GPU 上转换为 BGRA。根据局部边缘方向选择三次重建和沿斜线的插值权重，对亮度做双尺度增强，在平坦区域抑制噪点，限制边缘过冲。缩小时按覆盖面积抗锯齿。相同尺寸也处理已经被手机播放器放大的软边。

投屏使用异步 D3D11 时间戳，连续三次采样超过 5.6 毫秒才启用轻量模式。轻量模式将双三次核中间的两个同号权重合成一次双线性采样，使用九次采样重建并限制边缘过冲。处理尺寸、比例和裁切保持不变。平滑耗时连续六十次低于 2.2 毫秒时恢复完整算法。单文件导出始终使用完整算法。

整条投屏路径无需把每帧像素读回 CPU。单帧处理无需等待未来帧，不会凭空产生被压缩掉的真实细节。导出工具通过 Media Foundation 读写本地视频，有额外的像素传输和再次编码，其耗时不能用实时着色器的耗时估算。

公开思路参考了[抖音大型直播实践](https://developer.volcengine.com/articles/7599493821579132979)的清晰度与设备适配、[火山引擎播放器](https://docs.volcengine.com/docs/VideoLIVE/Advancedfeatures-2?lang=en)的接收端超分，以及 [AMD FSR 1](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-spatial/) 和 [NVIDIA Image Scaling](https://github.com/NVIDIAGameWorks/NVIDIAImageScaling) 的边缘感知缩放与锐化。这里使用项目自行实现的空间滤波器，无第三方模型、云端处理或厂商 SDK 依赖。

## 作为独立模块使用

在 x64 Visual Studio 开发者终端从仓库根目录执行，构建文件放在临时目录。

```powershell
$out = Join-Path $env:TEMP 'QingyeUpscale'
cmake -S packages/qingye-upscale -B $out -A x64
cmake --build $out --config Release --parallel 1
ctest --test-dir $out -C Release -V
```

独立程序原名为 QingyeVideo.exe。链接 CMake 目标 qingye_upscale 或包含 `<qingye/upscale.h>` 并链接 d3d11 和 d3dcompiler。使用独占的 D3D11 即时上下文，创建一次 Upscaler 并调用 init。在尺寸、目标纹理或设置改变时调用 prepare。将 BGRA 图像写入 native，逐帧调用 draw。交换链改变尺寸前调用 unbind 释放视图。Automatic 按视口处理，调用方可通过 displayMode 按显示器短边选择 Qhd 或 Uhd。

GPU 测试使用 D3D11 时间戳，预热后采集 40 帧，核对裁切比例、方向、留边、灰阶与过冲。P50 和 P95 只描述缩放和细节增强。测试不包含手机采集、网络、视频解码、交换链等待和屏幕扫描。
