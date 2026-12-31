use super::graph::{Edge, Graph, Kind::*, Node};

pub(super) const EXAMPLES: [(&str, &str); 3] = [
    ("订单流程", "git-branch"),
    ("服务架构", "network"),
    ("缓存原理", "database"),
];

pub(super) fn example(index: usize) -> Graph {
    let (steps, links): (&[_], &[_]) = match index {
        1 => (
            &[
                (
                    Input,
                    "客户端",
                    "提交订单请求与幂等键。",
                    "购物车",
                    "订单请求",
                    None,
                ),
                (
                    Service,
                    "订单服务",
                    "扣减库存成功后保存订单，再发布创建事件。",
                    "订单请求",
                    "订单号",
                    None,
                ),
                (
                    Service,
                    "库存服务",
                    "原子扣减库存并返回预留凭证。",
                    "商品与数量",
                    "预留结果",
                    None,
                ),
                (
                    Data,
                    "订单库",
                    "持久化订单及其状态。",
                    "订单明细",
                    "订单记录",
                    None,
                ),
                (
                    Service,
                    "消息队列",
                    "将事件异步交给订阅方。",
                    "订单已创建",
                    "待消费消息",
                    None,
                ),
                (
                    Output,
                    "通知服务",
                    "消费事件并发送下单通知。",
                    "订单号",
                    "通知回执",
                    None,
                ),
            ],
            &[
                (0, 1, "下单"),
                (1, 2, "预留库存"),
                (1, 3, "写入"),
                (1, 4, "发布事件"),
                (4, 5, "订阅"),
            ],
        ),
        2 => (
            &[
                (
                    Input,
                    "读取数据",
                    "应用带着查询键发起读取。",
                    "查询键",
                    "缓存请求",
                    None,
                ),
                (
                    Decision,
                    "缓存命中？",
                    "检查缓存中是否有尚未过期的值。",
                    "缓存请求",
                    "命中状态",
                    None,
                ),
                (
                    Output,
                    "返回缓存值",
                    "命中时直接返回，无需查询数据库。",
                    "缓存值",
                    "响应",
                    None,
                ),
                (
                    Data,
                    "查询数据库",
                    "未命中时从数据源读取最新值。",
                    "查询键",
                    "数据记录",
                    None,
                ),
                (
                    Process,
                    "写回缓存",
                    "把结果和过期时间一起写入缓存。",
                    "数据记录",
                    "缓存值",
                    None,
                ),
                (
                    Output,
                    "返回查询结果",
                    "本次请求使用刚读到的数据。",
                    "数据记录",
                    "响应",
                    None,
                ),
            ],
            &[
                (0, 1, ""),
                (1, 2, "命中"),
                (1, 3, "未命中"),
                (3, 4, ""),
                (4, 5, ""),
            ],
        ),
        _ => (
            &[
                (
                    Input,
                    "提交订单",
                    "用户确认商品、数量和收货地址，提交订单请求。",
                    "购物车、地址",
                    "订单请求",
                    None,
                ),
                (
                    Process,
                    "校验订单",
                    "确认下单信息完整，并按当前价格核算金额。",
                    "订单请求",
                    "已校验订单",
                    None,
                ),
                (
                    Decision,
                    "重复提交？",
                    "按请求编号查找已处理的订单，避免重复创建。",
                    "请求编号",
                    "是否已有订单",
                    None,
                ),
                (
                    Output,
                    "返回原订单号",
                    "请求编号已存在，直接返回第一次下单的结果。",
                    "已有订单",
                    "原订单号",
                    None,
                ),
                (
                    Process,
                    "创建订单",
                    "将订单记录写入数据库并分配唯一编号。",
                    "已校验订单",
                    "新订单",
                    None,
                ),
                (
                    Output,
                    "返回新订单号",
                    "创建成功，用户可以用订单号查询进度。",
                    "新订单",
                    "新订单号",
                    None,
                ),
                (
                    Input,
                    "读取商品明细",
                    "取出每项商品及购买数量。",
                    "订单请求",
                    "商品明细",
                    Some(1),
                ),
                (
                    Process,
                    "核对商品价格",
                    "对照商品目录重新计算总价。",
                    "商品明细",
                    "应付金额",
                    Some(1),
                ),
                (
                    Output,
                    "确认收货信息",
                    "检查地址和联系方式，输出可创建的订单。",
                    "地址、应付金额",
                    "已校验订单",
                    Some(1),
                ),
            ],
            &[
                (0, 1, ""),
                (1, 2, ""),
                (2, 3, "是"),
                (2, 4, "否"),
                (4, 5, ""),
                (6, 7, ""),
                (7, 8, ""),
            ],
        ),
    };
    let mut graph = Graph::default();
    for &(kind, title, detail, input, output, parent) in steps {
        let mut node = Node::new(kind, title);
        node.detail = detail.into();
        node.input = input.into();
        node.output = output.into();
        if let Some(i) = parent {
            let parent: &Node = &graph.nodes[i];
            node.parent = parent.id.clone();
        }
        graph.nodes.push(node);
    }
    for &(a, b, label) in links {
        let from: &Node = &graph.nodes[a];
        let to: &Node = &graph.nodes[b];
        graph.edges.push(Edge::new(&from.id, &to.id, label));
    }
    graph
}
