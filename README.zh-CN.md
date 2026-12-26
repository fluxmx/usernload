<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/brand/logo-light.svg">
    <img src="docs/brand/logo-light.svg" alt="usernload" width="440">
  </picture>
</h1>

<p align="center">
  <a href="https://github.com/fluxmx/usernload/releases/latest"><img alt="GitHub Release" src="https://img.shields.io/github/v/release/fluxmx/usernload?color=0969da"></a>
  <a href="LICENSE"><img alt="License MIT" src="https://img.shields.io/badge/license-MIT-238636"></a>
  <a href="Cargo.toml"><img alt="Rust" src="https://img.shields.io/badge/Rust-Linux-b7410e"></a>
  <a href="https://github.com/fluxmx/usernload/actions/workflows/tests.yml"><img alt="Linux tests" src="https://github.com/fluxmx/usernload/actions/workflows/tests.yml/badge.svg?branch=main"></a>
</p>

<p align="center"><a href="README.md">English</a> · 简体中文</p>

按 Linux 套接字所属用户汇总 TCP 速率，在终端实时显示下载和上传历史。默认不保存连接、地址或流量记录。

![模拟流量演示，选择用户、查看连接并切换单位](https://github.com/fluxmx/usernload/releases/latest/download/demo.gif)

## 安装

Linux 预编译文件支持 x86-64 和 ARM64，无需安装 Python 或 Rust。运行时需要 iproute2 的 `ip` 和 `ss`，并已挂载 sysfs。一般无需 root，统计范围取决于当前网络命名空间和系统权限。

### 从源码安装 Rust 版

在有稳定版 Rust 和 Cargo 的机器上运行 `cargo build --locked --release`。运行 `target/release/usernload` 或执行 `bash install.sh` 安装到用户目录。构建时可能需要联网获取依赖。

### 使用 curl 安装正式版

以下命令运行最新正式版的安装脚本。从 v2.0.0 开始，脚本安装 Linux 原生可执行文件，可直接升级同目录下通过独立脚本安装的 Python 旧版。

```sh
curl -fsSL https://github.com/fluxmx/usernload/releases/latest/download/install.sh | bash
```

可以直接用带版本号的链接固定安装版本。例如安装 v2.1.0：

```sh
curl -fsSL https://github.com/fluxmx/usernload/releases/download/v2.1.0/install.sh | bash
```

Rust 版发布后，安装脚本会根据 `uname -m` 选择 `usernload-linux-x86_64` 或 `usernload-linux-aarch64`，校验 SHA256 后安装。

默认路径为 `~/.local/bin/usernload`。如果找不到命令，请在 Shell 配置文件中加入 `export PATH="$HOME/.local/bin:$PATH"`，重新打开终端后运行 `usernload`。如需自定义安装目录，请在管道右侧的 bash 命令前设置 `USERNLOAD_BIN_DIR`。

重复执行 latest 安装命令即可升级。在管道右侧的 bash 前设置 `USERNLOAD_REF` 为正式版标签可指定含对应二进制文件的版本。此参数不再接受分支名。安装脚本会先检查新版本，通过后才替换旧文件。遇到软链接或缺少程序标记的文件会停止。卸载时可在仓库中执行 `bash install.sh --uninstall`，或使用以下命令。

```sh
curl -fsSL https://github.com/fluxmx/usernload/releases/latest/download/install.sh | bash -s -- --uninstall
```

## 使用

    usernload                         # 每秒采样，按用户名升序
    usernload -b                      # 按比特每秒显示，运行时按 b 切换
    usernload --bits --once           # 输出一次带宽统计
    usernload -i eth0 -t 2            # 使用 ip -br addr 查找本机设备名
    usernload -a 60                   # 显示过去 1 分钟的平均速率
    usernload --sort up --history 90
    usernload --scale auto            # 各用户独立线性刻度
    usernload --scale log             # 共享对数刻度
    usernload -s down --order asc     # 下载升序
    usernload --rx-max 30000000 --tx-max 5000000
    usernload --once                  # 采样一个间隔，输出文本
    usernload --highlight             # 启动时高亮当前用户行
    usernload highlight               # 同上
    usernload --ascii                 # 无 Unicode 支持的终端
    usernload --include-local         # 包含本机流量
    usernload --help

## 速率单位

默认使用字节每秒（B/s、KB/s、MB/s、GB/s）。使用 `-b` 或 `--bits` 以比特每秒（bps、kbps、Mbps、Gbps）启动。两种单位均按十进制换算，例如 12.50 MB/s 等于 100.00 Mbps。

按 `b` 同时切换网卡 RX/TX、用户上下行和 TCP 总计。切换保留历史采样、排序和曲线比例。固定刻度参数始终以字节每秒输入，例如 `--rx-max 125000000` 对应 1 Gbps。

分组标题汇总所有匹配用户的上下行速率，包括屏幕外的行。筛选不影响 **TOTAL TCP**、网卡计数和历史记录。

## 实时界面

终端达到 72 列时，顶部会显示网卡 RX 和 TX 曲线。**DOWN%** 和 **UP%** 按当前网卡的 SYSTEM 和 USERS 两组分别计算，分母是本组各自的下载、上传总速率。筛选和滚动不会改变分母。TOTAL TCP 不显示组内百分比，每条连接只计一次。数据不可用时显示短横线。占比从 102 列起显示。宽度为 176–189 列时，展开统计会隐藏占比，按 **t** 收起即可恢复。

详情页的 **RTT ms** 是平滑后的 TCP 往返时间，**RETX%** 是连接建立以来重传字节数占发送字节数的百分比，不能直接当作丢包率。终端不足 106 列时，按小写 **l** 在速率和这两项指标之间切换。采集在后台执行，详情页每 5 秒最多刷新一次进程名。

单击列名排序，再次单击反转方向。单击用户行选中，再次单击进入详情，右键返回。滚轮可切换用户或滚动连接列表。使用 `--no-mouse` 可让终端自行处理鼠标。

按大写 **W** 保存排序、活跃优先、速率单位、高亮、曲线刻度和采样间隔。配置文件位于 `$XDG_CONFIG_HOME/usernload/preferences.json`，默认是 `~/.config/usernload/preferences.json`。只有交互模式读取配置，命令行参数优先。可用 `--no-config` 忽略配置。配置中不保存连接和流量数据。

### NFS 和选中状态

启动时及之后每 30 次采样，程序读取 `/proc/self/mountinfo` 和可用的 `/proc/fs/nfsfs/servers`。UID 0 的 TCP 连接如果匹配已挂载的 NFS 服务器地址及端口，就单独列在 **SYSTEM → NFS** 下。多个挂载点共用同一条连接时只计一次。选中 NFS 后按 **Enter** 查看各服务器端点的速率，按 **e** 切换到连接明细。使用 `--no-nfs` 可恢复按原 UID 统计。

这种分类依据端点估算，无法排除 root 访问相同服务的其他连接，也无法区分共用挂载的具体用户。未识别的连接保留在原 UID 下。

**USER ↑** 表示按用户名升序排列，按 **r** 反转。**>** 只标记当前选中行所属分组。按 **Esc** 返回概览会取消选中，按 **Enter** 返回则保留选中。

## 快捷键和分组

| 按键 | 功能 |
|---|---|
| `?` | 在概览或详情页开关快捷键帮助框。Esc 也可关闭。打开帮助时保持原有采样或暂停状态。 |
| ← / → | 循环切换全部、各网卡及 lo，后台持续采样每张网卡 |
| h | 开关当前用户整行高亮 |
| b | 切换字节速率和比特速率 |
| n / d / u / c | 用户名升序、下载降序、上传降序、连接数降序 |
| r | 反转当前排序方向，列名箭头显示方向 |
| s | 轮换排序字段 |
| `/` | 在概览中按用户名片段或完整 UID 实时筛选，Enter 确认，Esc 清除 |
| a | 切换为只显示最近一次采样中有下载或上传流量的用户 |
| p | 在各分组内将有流量的用户排在前面，保留各自的排序，也可使用 `--active-first` |
| l | 窄屏详情页切换速率与延迟、重传指标 |
| W | 保存交互偏好 |
| Tab | 跳至另一分区的首位用户，帮助框内翻页 |
| ↑ / ↓ 或 k / j | 选择上一位或下一位用户，详情页滚动连接列表 |
| m | 在 shared、auto、log 之间循环切换，详情页同样有效 |
| g | 用保留历史重新计算自动刻度 |
| `t` | 显示或隐藏本次运行的统计表，后台继续统计 |
| 空格 | 暂停或恢复 |
| [ / ] | 减半或加倍采样间隔 |
| Enter | 查看选中用户详情，再按返回 |
| Esc | 从详情返回并取消选中，在概览中清除筛选和选中，重复按不会退出程序 |
| q 或 Ctrl+C | 退出程序。输入筛选词时，q 作为文字输入，Ctrl+C 仍可退出。 |

## 用户详情

默认不选中任何行。按上下键选中一行，按 Enter 打开实时详情。未选中时按 Enter 优先打开普通用户区第一行。选中状态按 UID 跟随排序，独立于 h 控制的本人高亮。详情中左右键切换网卡并保持 UID，当前网卡没有对应连接时显示零。

详情包括当前收发速率、历史曲线和已建立的 TCP 连接。每条连接显示本地端口、远端地址和端口、上下行速率，按收发速率之和降序排列。终端至少 84 列时显示可见的 PID 和进程名，受系统权限限制或未采样时显示短横线。仅在详情页采样时请求进程信息。使用代理时连接可能归属于代理进程。分享截图前请留意地址和账号信息。

交互模式默认关闭高亮。按 h 切换，启用时按启动进程的实际 UID 高亮当前用户。高亮随排序移动，保留下载和上传的配色。无颜色支持时使用反显。仅在该账号出现在当前视图时显示，--once 输出不带样式。

SYSTEM 固定在 USERS 上方，各自排序和滚动。root、nobody 及低于 /etc/login.defs 的 UID_MIN 的账号归入 SYSTEM。读不到阈值时使用 1000，可用 --uid-min 覆盖。无连接后默认保留空闲行 15 秒，用 --hold 0 立即移除。

## 历史曲线

最小终端 64 列 11 行。按 `m` 循环切换刻度，概览和详情页共用设置，历史数据保留。每张网卡分别维护下载、上传两套刻度。

| 模式 | 刻度 | 适用场景 |
|---|---|---|
| `shared`（默认） | SYSTEM 和 USERS 各自在分区内共享线性刻度 | 比较同一分区内的用户带宽占用 |
| `auto` | 每位用户的上下行各自使用独立线性刻度 | 查看单个用户的变化 |
| `log` | SYSTEM 和 USERS 各自在分区内共享对数刻度，按 log(1 + 字节/秒) 映射 | 大流量和小流量同时可见，柱高比例不等于速率比例 |

在 `shared` 和 `log` 下，每张网卡的 SYSTEM、USERS、TOTAL TCP 各自维护独立的下载和上传刻度。SYSTEM 中的 NFS 流量仍计入 TOTAL TCP，但不会压低 USERS 的曲线。跨分区比较请看速率数字。按 `g` 重算、切换网卡及查看详情时均沿用该规则。`auto` 仍按用户独立定标。

自动上限按 1、2、5 倍十进制档位提高，峰值移出窗口时保持不变。按 `g` 可根据当前网卡保留的历史重新定标。显式指定的 `--rx-max` 或 `--tx-max` 优先于自动刻度，超过上限按满格显示。

每列对应一次采样，最新在右。空白表示未采样，`·` 表示本次为零，`▁` 表示有流量但不足或等于满刻度的八分之一（线性模式）。ASCII 模式用 `.` 表示零，`_` 表示最低非零档。显示宽度随终端变化，最多保留 `--history` 个样本。

数字显示当前采样值。曲线只对连续非零的采样做指数平滑，默认时间常数 3 秒，`--smooth 0` 可关闭。某一方向变为零时当次立即显示点，下一次非零从实际采样值重新开始，不影响另一方向。切换单位不会改变曲线。

## 本次运行统计

SYSTEM 和 USERS 的每个用户行都按套接字 UID 汇总 TCP 流量，当前速率、历史曲线和 MIN、MAX、TOTAL 使用同一统计口径。NIC 只提供接口总量，无法直接拆分给用户。

概览默认每人一行。按 **t** 展开或收起 MIN、MAX、TOTAL 和会话统计。终端达到 176 列时，附加统计与用户名同行显示。较窄的终端至少需要 15 行才能在用户名下方显示附加统计。底部 SESSION 表分别列出网卡（NIC）和已观测 TCP 的上下行统计，宽屏至少需要 16 行，窄屏至少需要 20 行。按上下键选中用户后按 Enter，可查看该 UID 的统计。每张网卡独立累计，切换网卡、排序、重算刻度或用户暂时离开列表都不会清零。暂停期间不计，恢复时重新建立计数基线。退出后不保存。

- **DOWN AVG** 和 **UP AVG** 分别表示平均下载和上传速率。用 `-a 秒数` 或 `--average 秒数` 指定滚动窗口，取正整数，默认 300 秒。按 **?** 再按 **Tab** 可查看当前窗口时长。平均速率按窗口内观测到的字节数除以实际监测时长计算。启动时间不足一个窗口时按已有时长计算，空闲时间计入，暂停时间排除。横跨窗口边界的采样按时间比例折算。曲线平滑和历史长度设置不影响 AVG。

- MIN 和 MAX 是各采样区间平均速率的最小值和最大值，按实际经过时间计算，包含零速率，不经过曲线平滑。首个快照仅作基线。用户只在有连接或行仍处于保留期时记录速率。
- TOTAL 累加实际观测到的字节增量，按十进制字节显示。右上角日期左侧的 TOTAL HH:MM:SS 表示从首次采样开始累计的监测时长，暂停期间不计时，满 24 小时后按天和整小时显示，例如 `2day03h`。窄屏用 + 代替 TOTAL 前缀。按 `b` 只切换速率单位。网卡计数器连续且接口集合稳定时，改变采样间隔通常不影响相同起止时刻的 NIC 总量。TCP 可能漏掉短连接和连接关闭前的最后一段流量。
- 默认每秒采样一次。例如 0.25 秒内传完 100 MB，随后空闲 0.75 秒，按整秒测得 100 MB/s，对齐突发时段的 0.25 秒采样可测得 400 MB/s。用 `usernload -t 0.25` 或按 `[` 缩短间隔，按 `]` 延长。频繁采样会增加开销，实际间隔可能更长。切换间隔后已有极值保留，比较峰值时建议固定间隔。

## 统计口径

- NIC 读取 /sys/class/net 的 RX/TX，包括 UDP 和协议开销。默认汇总非 lo 接口，桥、隧道和虚拟设备可能重复计数。指定接口看单网卡。
- TOTAL TCP 按已建立 TCP 连接计算相邻采样的字节差，使用单调时钟。概览通过 Linux SOCK_DIAG 直接读取计数器。读取失败时，本次运行后续改用 `ss`。详情页使用 `ss -p` 获取进程名。默认排除本机目标，避免本地代理两次计数。指定 lo 自动包含本机连接。按网卡过滤依据源地址，策略路由、VPN、跨接口回包可能与实际出口不同。
- 套接字 UID 不一定是发起任务的账号。共享代理会归到代理进程账号，未识别或关闭分类的内核 NFS 连接可能归到 root。不能由此拆分用户各自的 NFS 读写。
- 短连接、采样间隔内关闭的连接、不可见连接、UDP/QUIC 可能漏计。系统省略 uid:0 时按 UID 0 处理。新连接计入首次观测到的累计字节。适用于观察趋势，不适合计费。

## 开发与测试

在项目根目录运行 `cargo test --locked` 和 `bash tests/install.sh`。在支持 SOCK_DIAG 的 Linux 上执行 `cargo test live_backends -- --ignored --nocapture` 可对比实时采样。

如需重新生成演示图，请安装 Cargo、Python 3、Pillow 和 DejaVu Sans Mono 字体，再运行 `bash docs/build-demo.sh`。脚本使用模拟数据，逐帧验证生成的 `docs/demo.gif`。Git 已忽略此文件。每次发布正式版时，GitHub Actions 从对应标签生成 GIF 并上传到该版本的 Release。README 展示最新正式版的演示图。

### 发布正式版

更新 `Cargo.toml` 中的版本并同步 `Cargo.lock`。可选填 `docs/releases/vX.Y.Z.md`。在已提交的版本上创建并推送一个新标签，例如 2.0.2。

```sh
git tag -a v2.0.2 -m "usernload v2.0.2"
git push origin refs/tags/v2.0.2
```

更新已有正式版标签时，若最新提交没有改动 Rust 源码、依赖、安装或演示脚本，工作流可同步发布说明，保留原有下载文件。

只有新建的 `vX.Y.Z` 正式版标签会触发发布。Rust 和安装脚本测试全部通过且版本号与标签一致后，GitHub Actions 会上传独立安装文件和 SHA256SUMS，标记为 Latest。未填写发布说明时由 GitHub 自动生成。普通分支推送、拉取请求和手动运行测试都不会发布。

## 许可证

[MIT](LICENSE) © 2026 fluxmx
