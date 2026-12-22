# kid-control3

家庭平板管控系统 v3 — Rust 重写版。

管理孩子的华为/苹果平板上网时间，通过爱快（iKuai）路由的 MAC 访问控制实现设备级断网，配合 Telegram 审批的积分系统激励学习。

## 功能

**管控核心**
- 基于爱快 MAC 访问控制的设备级封禁（一条规则同时覆盖 IPv4/IPv6）
- 每日使用时间限制 + 设备级覆盖
- 30 秒控制周期，实时封禁/解封
- 大人模式、允许时段、假期模式
- 用量统计：爱快 L7 应用流量增量 + DNS 域名判定，按分钟取并集

**积分系统**
- 孩子通过 Telegram 申请积分（补课/作业/其他）
- 管理员 Telegram 内联按钮审批（✅同意 / ❌拒绝）
- 积分兑换平板使用时间（30min / 60min）
- 周额度管理（每种类型每周一次）
- 完整交易记录 + 余额查询

**管理后台**
- Web 管理界面（设备卡片、积分管理、设置）
- 孩子专属积分页（申请/兑换/历史）
- API 端口：管理端 18089，孩子端 18090

## 技术栈

| 层 | 技术 |
|---|------|
| 后端 | Rust + Axum 0.8 + rusqlite |
| 前端 | React 18 + TypeScript + Vite + TailwindCSS |
| 数据库 | SQLite (WAL mode) |
| 通知 | Telegram Bot API (getUpdates polling) |
| 网络 | 爱快 REST API v4.0（MAC 访问控制 + L7 应用统计） |
| DNS | MOSDNS API 域名分类 |

## 项目结构

```
kid-control3/
├── src/
│   ├── main.rs           # 入口，双端口启动
│   ├── api/
│   │   ├── points.rs     # 积分 CRUD + 审批
│   │   ├── control.rs    # 设备封禁/解封
│   │   ├── data.rs       # 数据查询
│   │   └── config_api.rs # 配置管理
│   ├── db.rs             # SQLite 数据库
│   ├── config.rs         # 配置管理
│   ├── telegram.rs       # Telegram 通知 + 轮询
│   ├── router/
│   │   └── ikuai/        # 爱快 REST v4.0（mac 封禁 / 客户端 / App 流量）
│   ├── detector/
│   │   ├── activity.rs      # 活动检测（DNS + 衰减窗口）
│   │   ├── ikuai_usage.rs   # 爱快 App 流量增量 → 分钟判定
│   │   ├── monitor_sets.rs  # 监控 App 清单（config 表读写）
│   │   ├── dns_collector.rs # DNS 域名采集
│   │   └── domain_rules.rs  # 域名分类规则
│   └── scheduler/
│       ├── collect.rs    # 控制周期 + 数据采集
│       └── cache.rs      # 缓存刷新
└── web/
    └── src/
        ├── App.tsx       # 路由
        ├── components/
        │   ├── Dashboard.tsx    # 管理仪表盘
        │   ├── PointsPage.tsx   # 积分管理
        │   ├── SettingsPage.tsx # 设置页
        │   └── Layout.tsx       # 布局
        ├── api.ts        # API 调用
        └── kid.tsx       # 孩子端入口
```

## 部署

### Docker（推荐）

```bash
# 1. 构建镜像
docker build -t kirin1989/kidcontrol3-ikuai:latest .

# 2. 准备 .env 文件
cp .env.example .env
# 编辑 .env 填入实际值

# 3. 启动容器
docker run -d \
  --name kid-control3 \
  --restart unless-stopped \
  --env-file .env \
  -v /path/to/data:/data \
  -p 18089:18089 \
  -p 18090:18090 \
  kirin1989/kidcontrol3-ikuai:latest
```

### 环境变量

| 变量 | 必填 | 说明 |
|------|------|------|
| `IKUA_BASE_URL` | ✅ | 爱快 REST 地址，必须 https（http 下写操作静默失败） |
| `IKUA_TOKEN` | ✅ | 爱快后台生成的 API token |
| `TELEGRAM_BOT_TOKEN` | ✅ | Telegram Bot Token |
| `TELEGRAM_CHAT_ID` | ✅ | 审批通知群组/私聊 ID |
| `HTTP_PROXY` | | Telegram API 代理 |
| `MOSDNS_URL` | | DNS 采集源地址（IP:端口），多个用逗号分隔，如 `192.168.254.1:80,10.1.1.149:80`；各源日志合并去重 |
| `DB_PATH` | | 数据库路径，默认 `/data/kid-control.db` |
| `LISTEN_ADDR` | | 管理端监听地址，默认 `0.0.0.0:18089` |
| `KID_LISTEN_ADDR` | | 孩子端监听地址，默认 `0.0.0.0:18090` |

### GitHub Actions

推送 `main` 分支 → 构建并推 `latest` + commit sha；推 `ros-*` / `ikuai-*` 语义 tag → 构建同名标签。

```
docker pull kirin1989/kidcontrol3-ikuai:latest
```

**回退到双后端（含 ROS）版本**：`kirin1989/kid-control3:ros-final`。该镜像只更新到移除 ROS 之前那一刻，环境变量照旧用爱快的即可。

## API

### 管理端 (18089)

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/data` | 设备状态、活动数据 |
| GET | `/api/points/balance` | 所有用户积分余额 |
| POST | `/api/points/set` | 管理员手动调整积分 |
| POST | `/api/points/apply` | 申请积分（模拟） |
| POST | `/api/points/approve` | 审批积分请求 |
| POST | `/api/points/exchange` | 兑换积分 |
| GET | `/api/points/pending` | 待审批列表 |
| GET | `/api/points/my?user_id=N` | 个人积分历史 |
| POST | `/api/pause` | 暂停设备 |
| POST | `/api/switch` | 切换设备开关 |
| GET | `/api/settings` | 获取设置 |
| POST | `/api/settings` | 更新设置 |

### 孩子端 (18090)

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/points/balance` | 积分余额 |
| POST | `/api/points/apply` | 申请积分 |
| POST | `/api/points/exchange` | 兑换时间 |
| GET | `/api/points/my` | 积分历史 |
| GET | `/api/points/pending` | 待审批列表 |

## 数据库

SQLite WAL 模式，关键表：

- `users` — 用户（admin/lisa/huawei）
- `point_transactions` — 积分交易记录
- `point_requests` — 积分申请审批
- `weekly_quota` — 周额度跟踪
- `config` — 配置键值对
- `video_windows` — 每分钟一行的活动判定（ACTIVE/IDLE + activity_type）
- `video_sessions` — 设备使用会话
- `event_log` — 管控事件（封禁/解封/开关/大人模式/加减时间）

## 开发

```bash
# 后端
cargo check        # 类型检查
cargo test         # 单测
cargo build        # 编译

# 前端
cd web && npm install
npx tsc --noEmit   # TypeScript 检查
npx vite build     # 构建

# 提交前验证
cargo check && cargo test && cd web && npx tsc --noEmit && npx vite build
```

## 已知问题

- SFTP 在绿联 NAS 上不可用，传输文件用 base64 管道
- SQLite `datetime('now')` 返回 UTC，代码中已加 `+8 hours`
- NAS 容器只能通过 WebUI 操作，不能 SSH docker compose
- 爱快 L7 只给「当天各 App 累计字节」，没有连接级时间戳：用量靠每分钟采样求增量，切场景时可能掉 1-2 分钟 IDLE