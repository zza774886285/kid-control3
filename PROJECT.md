# kid-control3

## 一句话定位
家庭平板管控系统的 Rust 重写版 — 更高性能，双端口（管理端+孩子积分页），含积分系统。

## 技术栈
- 后端：Rust（Axum 0.8 + rusqlite + reqwest + tracing）
- 前端：React 18 + TypeScript + Vite + TailwindCSS 4
- 数据库：SQLite
- 部署：Docker on NAS110
- CI：GitHub Actions → DockerHub

## 代码规范
- 加载 Skill：`code-standards`
- 格式化：rustfmt 默认配置（缩进 4 空格，行宽 100）
- 错误处理：`anyhow::Result`，禁止 `.unwrap()`
- 日志：`tracing` crate，禁止 `println!`

## 目录结构
```
kid-control3/
├── src/
│   ├── main.rs        # Axum 入口，路由注册
│   ├── config.rs      # 配置管理
│   ├── db.rs          # SQLite 数据库 + 用量统计
│   ├── router/
│   │   └── ikuai/     # 爱快 REST v4.0（client/mac/clients/usage）
│   ├── detector/
│   │   ├── activity.rs     # 活动检测（DNS + 衰减）
│   │   ├── ikuai_usage.rs  # 爱快 App 流量增量 → 分钟判定
│   │   ├── monitor_sets.rs # 监控清单（config 表）
│   │   ├── dns_collector.rs
│   │   ├── domain_rules.rs
│   │   ├── ip_registry.rs
│   │   └── app_catalog.rs
│   ├── scheduler/     # collect.rs 控制周期 + 采集 / cache.rs
│   ├── api/           # data / control / points / monitor / settings
│   └── telegram.rs    # 审批通知
├── web/
│   ├── src/
│   └── package.json
├── Cargo.toml
└── docker-compose.yaml
```

## 核心模块
| 模块 | 职责 | 文件 |
|------|------|------|
| 路由后端 | 爱快 REST v4.0：MAC 封禁、客户端查询、App 流量 | `router/ikuai/` |
| 活动检测 | DNS 命中 + 衰减窗口判定 ACTIVE/IDLE | `detector/activity.rs` |
| 用量统计 | 爱快 App 增量 ∪ DNS 分钟判定 | `detector/ikuai_usage.rs`、`db.rs` |
| DNS 采集 | 从 atomdns 采集 | `dns_collector.rs` |
| 积分系统 | 申请/兑换/审批/Telegram 通知 | `api/points.rs` |
| 定时采集 | 60 秒采集 + 30 秒控制 | `scheduler/collect.rs` |
| 监控开关 | web 端控制哪些 App 计入时长（DB config，1 分钟生效） | `detector/monitor_sets.rs`、`api/monitor.rs` |
| 活动日志 | 设备 × 时间段在干什么 + 封禁/调时间事件 | `api/data.rs`、`web/.../LogsPage.tsx` |

## 部署信息
- 位置：NAS10.1.1.110
- 端口：18089（管理端）、18090（孩子积分页）
- 容器名：kid-control3
- 镜像：`kirin1989/kidcontrol3-ikuai:latest`（2026-12 起；旧仓库 `kirin1989/kid-control3` 冻结在 tag `ros-final`）
- 回退：换回 `kirin1989/kid-control3:ros-final`，环境变量不变（旧版也支持爱快后端）
- GitHub：`zza774886285/kid-control3`

## 已知坑点
1. **SQLite datetime('now') 返回 UTC** — 需显式加 8 小时转 CST
2. **Vite 多入口构建** — build 脚本需动态替换 JS 哈希
3. **SFTP 不可用** — 绿联 NAS 只能用 base64 管道传输文件
4. **config.rs 增减 30 分钟 bug** — `> 0` 判断导致 0 分钟 override 无效
5. **积分兑换不生效** — 需用 `get_current_limit` 获取实际限额
6. **SPA 路由 404** — ServeDir 需添加 SPA fallback
7. **ip6.arpa 噪声** — 逆向 DNS 查询填满 200 条配额
8. **监控清单以 DB 为准** — `MONITOR_VIDEO_APPS` / `MONITOR_GAME_APPS` / `MONITOR_OTHER_APPS` 存在 config 表，`DPI_VIDEO_APPS` 等 env 只在键不存在时播种一次；改 env 不会再覆盖 web 开关
9. **全部关掉监控** — 缓存会被主动清空并保持新鲜，用量归零；不要让它回退到旧的 `video_windows` 计数
10. **日志页没有 DPI 桶** — 分段明细由前端用 `windows`（每分钟一行）拼 10 分钟段，一个格子的分钟数 = 该段内判定为在用的分钟数，不是墙上时间

## 路由后端（2026-12 起只剩爱快）

ROS CHR 下线后，`src/ros/`（RouterOS REST 实现）与 `src/detector/dpi_source.rs`（ROS-DPI 的 MySQL 数据源）已移除，`RouterClient` 只包一个爱快客户端。需要双后端版本时用镜像 `kirin1989/kid-control3:ros-final`。

爱快侧实测结论（2026-12-18，小米音箱 + 周芓翕平板）：
- MAC 黑名单 `enabled=yes` 后外网流量降 99.9%，**IPv6 同样被拦**，内网通信保留
- 规则 1~2 秒生效，撤销同样快；新建用 POST，改状态用 PUT（body 带 id），删除用带 id 的 DELETE
- 爱快 `client-app-protocols` 不支持 IPv6 参数，v6 只有总量没有 App 明细
- **DHCPv6 访问控制拦不住 SLAAC**：`network/dhcp6/access-control`（黑名单按 MAC）加了规则后平板照样拿 v6 地址、照样有流量，所以“封 v6 逼走 v4”这条路走不通，别在这上面花时间

## 用量数据源（2026-12）

`src/detector/ikuai_usage.rs`：
- 每 60 秒调 `/monitoring/clients/app-protocols/load?ip=&mac=` 拿当天各 App 累计字节
- 单 App 增量 ≥ 30KB 视为在用，把上一轮到本轮之间的分钟标记成对应类别，最多回填 3 分钟（爱快统计有 1~2 分钟延迟）
- 中文 App 名按关键词映射回 rosdpi id，仍受 `MONITOR_VIDEO_APPS` 等开关约束
- `db.get_daily_active_minutes` 今日路径：video_windows 的 ACTIVE 分钟 ∪ 爱快 minute_map（同一分钟游戏优先）；历史日期按 ACTIVE 行归并到分钟
- 空档桥接：相邻两段之间断 ≤ `USAGE_BRIDGE_MIN`（默认 3，`config` 表可调，0=关闭）分钟时，中间补成前一段类别。切场景/加载会让某一分钟没增量掉成 IDLE，不补就会出现「10 分钟只算 8 分钟」── 当天实测楷依 135→137 分钟
- 局限：爱快只对 IPv4 终端给 App 明细，设备若只有 v6 流量，这一层取不到数据会自动回退 DNS 计数

## 定时断网（2026-12）

`CURFEW_<MAC>` = `"HH:MM"`（config 表，设置页每个设备一个时间输入框，留空=关闭）。
到了这个时间点，管控循环（30 秒一轮）强制封禁，不消耗限额、不等超限；次日 0 点自然解除。
优先级在大人模式之后、开关关闭之前：`大人模式放行 > 开关关闭 > 定时断网 > 超限`。
断网期间采集按 blocked 记 IDLE，不计入当天用量。

## 依赖关系
- 路由后端：只有爱快 REST v4.0（250），需 `IKUA_BASE_URL` + `IKUA_TOKEN`
- atomdns（141:80，原 mosdns 9099 已撤）：DNS 采集
- kid-control2：前身项目（Python 版本）

## 当前状态
- 最后更新：2026-12
- 稳定性：开发中（已修复 10 个 bug，编译通过）
- 未解决问题：积分系统 Telegram 通知需 .env 配置；爱快后端暂无连接明细，用量统计仍靠 DNS 兜底
- 备注：Rust 版本性能更好，但开发迭代速度慢于 Python
