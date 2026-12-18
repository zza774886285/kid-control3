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
│   ├── db.rs          # SQLite 数据库
│   ├── ros_client.rs  # ROS REST API 客户端
│   ├── firewall.rs    # 防火墙操作（IPv4/IPv6）
│   ├── detector.rs    # 活动检测引擎
│   ├── dns_collector.rs # DNS 采集
│   ├── collector.rs   # 定时采集调度
│   ├── points.rs      # 积分系统
│   └── error.rs       # 错误类型
├── web/
│   ├── src/
│   │   ├── api.ts
│   │   ├── types.ts
│   │   └── pages/
│   └── package.json
├── Cargo.toml
└── docker-compose.yml
```

## 核心模块
| 模块 | 职责 | 文件 |
|------|------|------|
| ROS 客户端 | 调用 RouterOS REST API | `ros_client.rs` |
| 防火墙 | IPv4/IPv6 阻止/解封 | `firewall.rs` |
| 活动检测 | DNS + 带宽双信号判定 | `detector.rs` |
| DNS 采集 | 从 mosdns 采集 | `dns_collector.rs` |
| 积分系统 | 申请/兑换/审批/Telegram 通知 | `points.rs` |
| 定时采集 | 60 秒周期采集 | `scheduler/collect.rs` |
| 监控开关 | web 端控制哪些 App 计入时长（DB config，30 秒生效） | `detector/app_catalog.rs`、`api/monitor.rs` |
| 活动日志 | 设备 × 时间段在干什么 + 封禁/调时间事件 | `api/data.rs`、`web/.../LogsPage.tsx` |

## 部署信息
- 位置：NAS10.1.1.110
- 端口：18089（管理端）、18090（孩子积分页）
- 容器名：kidcontrol
- 镜像：`kirin1989/kid-control3:latest`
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
10. **日志页 DPI 降级** — `activity-log` 的 buckets 依赖 DPI 连接池，连不上时前端用 kc3 分钟判定兜底（无字节数）

## 双后端（2026-12）

`src/router/mod.rs` 用 enum dispatch 包住两套实现，调用点只认 `RouterClient`。

| 能力 | ros | ikuai |
|------|-----|-------|
| 断网 | address-list 加 IP + IPv6 family 规则切 disabled | MAC 访问控制黑名单（一条覆盖 IPv4+IPv6） |
| 状态查询 | address-list 条数 | mac-rules 的 enabled |
| MAC→IP | `/ip/arp` | `/network/dhcp/static` + `/network/dhcp/clients` |
| 连接明细 | `/ip/firewall/connection` | 暂无（返回空，判定回退 DNS 信号） |

环境变量：`ROUTER_BACKEND=ros|ikuai`，ikuai 需要 `IKUA_BASE_URL`（必须 https）+ `IKUA_TOKEN`。

**回退 ROS**：`.env` 把 `ROUTER_BACKEND` 改回 `ros`、填好 `ROS_*`，重建容器。ROS 实现原样保留，不用换镜像。

爱快侧实测结论（2026-12-18，小米音箱 + 周芓翕平板）：
- MAC 黑名单 `enabled=yes` 后外网流量降 99.9%，**IPv6 同样被拦**，内网通信保留
- 规则 1~2 秒生效，撤销同样快；新建用 POST，改状态用 PUT（body 带 id），删除用带 id 的 DELETE
- 爱快 `client-app-protocols` 不支持 IPv6 参数，v6 只有总量没有 App 明细
- **DHCPv6 访问控制拦不住 SLAAC**：`network/dhcp6/access-control`（黑名单按 MAC）加了规则后平板照样拿 v6 地址、照样有流量，所以“封 v6 逼走 v4”这条路走不通，别在这上面花时间

## 用量数据源（2026-12）

`src/detector/ikuai_usage.rs` 替代 ROS-DPI 的 MySQL：
- 每 60 秒调 `/monitoring/clients/app-protocols/load?ip=&mac=` 拿当天各 App 累计字节
- 单 App 增量 ≥ 30KB 视为在用，把上一轮到本轮之间的分钟标记成对应类别，最多回填 3 分钟（爱快统计有 1~2 分钟延迟）
- 中文 App 名按关键词映射回 rosdpi id，仍受 `MONITOR_VIDEO_APPS` 等开关约束
- `db.get_daily_active_minutes` 顺序：爱快增量 → DPI MySQL → video_windows(DNS)
- 局限：爱快只对 IPv4 终端给 App 明细，设备若只有 v6 流量，这一层取不到数据会自动回退 DNS 计数

## 依赖关系
- 路由后端二选一（`ROUTER_BACKEND`）：`ros` → ROS 250（RouterOS）REST API；`ikuai` → 爱快 REST v4.0
- atomdns（141:80，原 mosdns 9099 已撤）：DNS 采集
- kid-control2：前身项目（Python 版本）

## 当前状态
- 最后更新：2026-12
- 稳定性：开发中（已修复 10 个 bug，编译通过）
- 未解决问题：积分系统 Telegram 通知需 .env 配置；爱快后端暂无连接明细，用量统计仍靠 DNS 兜底
- 备注：Rust 版本性能更好，但开发迭代速度慢于 Python
