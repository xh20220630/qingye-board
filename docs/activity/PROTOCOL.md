# 通用行为会话协议 v1

协议描述一个人在一台设备的一段时间里，依次处于什么情境、做了什么、操作对象和可确认的结果是什么。观察到的事实、系统推断和预测分别处理。手机、电脑、穿戴设备都可以产生同一结构，采集权限和可观察的内容由对应系统决定。

- [会话 JSON Schema](session.schema.json) 定义交换格式。[手机示例](phone.session.json) 有两次日程查看、一次路线比较、一次收藏和一次提醒设置。
- [训练 JSONL 单行 Schema](training.schema.json) 定义两种样本。索引、Markdown、训练样本都可以从原始会话重建。
- [使用手册](../ACTIVITY.md) 介绍桌面程序的导入、查询、导出、删除和本机数据保护。

## 边界

```mermaid
flowchart LR
  W[Windows 观察器] --> T[Timeline 稳定确认]
  A[其他设备适配器] --> T
  A --> J[Session JSON]
  T --> S[有序会话]
  J --> V[版本和语义校验] --> S
  S --> D[本机加密存储]
  D --> R[恢复及重放]
  S --> P[画像和每日回顾]
  S --> M[Markdown]
  S --> L[在线学习和预测]
  R --> P
  R --> L
  L --> E[JSONL 训练样本]
```

| 层 | 项目位置 | 职责 |
| --- | --- | --- |
| 设备适配 | `src/activity/{capture,classify,evidence,ocr,projects,screen}.rs` | 从系统能提供的线索中提取前台观察或已确认的瞬时操作，去掉无关与敏感字段 |
| 协议与聚合 | `packages/activity-core/src/{model,timeline}.rs` | 版本校验、去抖、补充证据、区间收口、稳定时间线 |
| 投影 | 核心库的 `report.rs`、`day.rs` | 同一会话生成有序摘要、日切片、标签索引、活跃时段与分类切换 |
| 学习 | 核心库的 `learning.rs` | 提取特征、按顺序预测再学习、历史重放、样本导出 |
| 文件接口 | 核心库的可选 `files` 特性 | 带大小限制的读取、校验、原子另存、控制台程序 `qingye-protocol` |
| 桌面宿主 | `src/activity/{worker,checkpoint,storage,app,controls,view}.rs` | 录制生命周期、撤销过期任务、增量存储、历史管理和 GPUI 交互 |

核心库独立于 GPUI 和 Windows 采集接口。设备可以直接输出会话文件，也可以使用核心库把不稳定的观察聚合成节点。当前实现按单个使用者管理不同设备的多次会话，没有远程控制或网络同步服务。

## 会话与时钟

交换文件采用 UTF-8 JSON，一份文件一段会话。桌面文件工具接受不超过 64 MiB 的输入。先用 Schema 检查字段和类型，再调用 `Session::from_json` 或 `qingye-protocol validate` 检查跨字段约束。v1 只接收已定义的键。新增操作可使用通用动作和主题，改变结构时升级版本。

| 字段 | 含义 |
| --- | --- |
| `schema_version` | 整数 1。版本不支持时拒绝解析 |
| `id` | 小写带连字符的 UUID，每次录制新建。重复导入同一编号不会覆盖或二次训练 |
| `device` | `kind` 和 `platform` 是开放字符串。常用类型有 `computer`、`phone`、`tablet`、`wearable`。可选 `id` 建议使用随机本地别名 |
| `started_at` | 带 UTC 偏移或 Z 的 RFC 3339 时间，秒后最多三位小数，不接收闰秒 |
| `elapsed_ms` | 非负整数，开始到结束的实际跨度，包含手动暂停和空白，最长 366 天 |
| `status` | `recording`、`completed` 或 `interrupted`。导入与训练集文件只接收结束或中断的会话 |
| `nodes` | 按发生顺序的数组。无关键行为时可以为空 |

使用单调时钟计算偏移，绝对时间为起点加偏移。会话期间使用起点记录的固定时区偏移。时区改变时适配器可结束并重新开一段。每日回顾按记录设备当时的本地日期，跨午夜切成半开区间。不同设备的停留时长分别累计，同一时间多设备在用会分别计入。

## 行为节点

| 字段 | 含义 |
| --- | --- |
| `seq`、`offset_ms`、`duration_ms` | 从 1 开始连续编号。非递减偏移，同毫秒按序号排序。停留区间不得越过会话结束或与另一前台区间重叠 |
| `action` | 持续情境可用 `operation`、`app`、`site`、`document`、`workspace`、`content_changed`。瞬时动作可用 `event`、`project_started`、`mark`。控制边界为 `pause`、`resume`、`idle`、`return` |
| `operation` | 仅与 `operation` 或 `event` 一起提供。必填 `verb` 描述观察到的动作，可选 `target` 描述对象，`outcome` 只填有依据的结果。无需扩充动作枚举就能描述滑动页面、切换模式、收藏或共享等设备事件 |
| `category` | `browsing`、`documents`、`development`、`communication`、`creation`、`media`、`tools`、`other`、`timeline`。未知领域用 `other` 配合主题 |
| `source` | `adapter`、`accessibility`、`foreground`、`browser`、`window_title`、`screen`、`tcp_listener`、`manual`、`inactivity`，指出依据 |
| `app`、`title`、`domain`、`location`、`document`、`project`、`port` | 按需补充可辨识的对象。未知值省略。不要在路径和标题中放入凭据或未经处理的查询串 |
| `scene_changes`、`visible_text` | 可选画面变化次数和短文字线索，v1 最多八行，每行最多 256 字符。Windows 适配端进一步缩至三行。协议中不嵌入截图 |
| `labels`、`tags` | 适配端可提供至多 16 个不重复的主题 `labels`。派生索引 `tags` 可以省略或置空，由核心补齐。提供非空索引时必须与字段一致 |

瞬时动作可落在已存在的前台区间内，时长和画面变化次数为零。进入暂停或空闲前须结束前台区间。恢复后重新观察，未观察的间隔留空。浏览 A、切换到 B、返回 A 保留三个节点。Markdown 中的每个序号对应源会话中的同一节点，摘要选取第一条画面线索。要取回所有证据请读取 JSON。

## 接入一个新设备

若系统有可靠的语义事件，可参照手机示例直接写文件。若系统以采样方式报告状态，可以使用下列 Rust 入口。采集器持有临时上下文键，应用切换后应换键。键本身不进入交换文件。

```rust
use qingye_activity_core::{
    model::{Action, Activity, Category, Device, Operation, Source},
    timeline::{Observation, Sample, SamplingPolicy, Timeline},
};

fn record() -> anyhow::Result<String> {
    let policy = SamplingPolicy { stable_ms: 0, gap_ms: 120_000, ..Default::default() };
    let mut timeline = Timeline::with_policy(Device::new("tablet", "example"), policy);
    let mut activity = Activity::new(Action::Operation, Category::Creation, Source::Adapter, "画板");
    activity.operation = Some(Operation {
        verb: "编辑".into(),
        target: Some("封面".into()),
        outcome: None,
    });
    timeline.sample(0, Sample::from(Observation { key: 7, activity, scene_changed: false }));
    timeline.mark(2_500);
    let session = timeline.finish(10_000);
    session.validate()?;
    Ok(serde_json::to_string_pretty(&session)?)
}
```

`stable_ms` 控制候选停留，`gap_ms` 控制多久没有采样就断开，`enrich_ms` 控制网页地址迟到时允许补充的时间，`scene_interval_ms` 限制同一情境内画面变动的计数频率。明确的点操作使用 `Timeline::event`。锁定或不可观察时投递 `Sample::Skip`，空闲时投递 `Sample::Idle`。暂停时调用 `pause` 并停止采集，所有入口都使用同一条非递减毫秒时间轴。

## 从记录到模型

每次收到确认节点，`BehaviorModel::update_live` 处理新增部分。同一序号仅补充识别文字时不重复训练。网络地址等训练特征订正时可按已保存会话和当前前缀重建。启动、导入或删除时按时间顺序重放。不同会话独立维护前一步和前两步，所以交错的两台设备不会互相制造切换样本。

1. 将应用、设备类型、平台、类别、动作与已知对象投影为一个状态。对象优先取操作目标，其次是域名、项目名、文档名。相同状态的连续观察只代表同一活动，标记不产生预测目标。
2. 根据前两步、当前状态与四小时时段、当前状态、同设备类型的应用与时段、同设备类型的应用依次寻找至少有两条后续记录的计数表。展示频率最高的至多三个不同后续活动及分母。
3. 真实后续活动出现时，先核对上一步已做出的首选预测，再更新计数。没有预测的记录不计入命中率。暂停、空闲、会话切换和观察中断隔开序列。连续点事件相隔超过十分钟也会断开。
4. 每日模型以本地日期为单位去重，分母为历史活跃日数。当天和未来的活动不参与当天预测。同星期几至少有三个历史活跃日时优先采用它们，其他情况下使用全部往日。少于两个活跃日时暂不展示。

`Profile::build` 生成 `hourly_ms`、分类切换次数及 `tag_index`。有标题时用标题建立内容索引，没有标题时使用通用操作的对象。每个标签含累计停留、出现次数、活跃天数与 `nodes`。先按零基的 `session_index` 在 `session_ids` 找到原始会话，再用一基的 `seq` 取回节点。

`BehaviorModel::predictions(date)` 返回可序列化的预测快照。命令行 `predict` 以执行当天为 `local_date`。即使没有可用候选，仍然可以读取统计指标。

| 字段 | 含义 |
| --- | --- |
| `context` | 最近活动的特征，最后遇到控制边界时可能为空 |
| `next_activity` | 从最近活动推断的下一种不同活动，使用全部输入会话的历史 |
| `daily_activities` | 指定日期可能出现的活动，只使用该日期之前的活跃日 |
| `basis`、`items` | 各组候选的依据和至多三项结果。每项包含 `feature`、出现次数 `occurrences` 与样本数 `samples`。样本不足时为空数组 |
| `metrics`、`active_days` | 观察数 `observations`、不同状态之间的切换数 `transitions`、有预测可验证的次数 `evaluated`、首选命中次数 `correct` 与历史活跃日数 |

画像、回顾、预测和训练集都接受多份已结束或已中断的会话。回顾按设备本地日期选取节点，画像的会话清单按起点从新到旧，同起点按 UUID 降序。学习时单独按实际时间顺序重放。四类输出都可以通过[命令行工具](../ACTIVITY.md#其他设备与脚本)生成。

## 训练集

`write_dataset` 与桌面预测使用同一个特征提取器和顺序重放过程。JSONL 每行都有 `schema_version`、`task`、`source`、`input`、`target`，星期一至星期日为 1 至 7，本地小时为 0 至 23。

| 任务 | 输入 | 监督目标 | 溯源 |
| --- | --- | --- | --- |
| `next_activity` | 上一个已知状态，可为空。当前状态、当前节点的星期和小时 | 后续第一个不同状态 | 会话 UUID 和两个源节点序号 |
| `daily_activities` | 星期及最近至多七个已结束的历史活跃日的活动集合 | 本地日期内实际出现的去重活动 | `local_date` |

训练时只将 `input` 用作特征，按会话和日期划分训练与验证数据，避免把目标或同一序列的未来节点送入模型。数据集仍可能包含个人使用习惯和对象名称。导出后请按个人资料保管。
