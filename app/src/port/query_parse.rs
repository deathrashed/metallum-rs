//! The parsing half: query stages and the expression parser.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum QueryOp {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    Contains,
    StartsWith,
    EndsWith,
    Matches,
    In,
    NotIn,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AggKind {
    Count,
    Min,
    Max,
    Avg,
}

pub enum QueryNode {
    Where {
        field: String,
        op: QueryOp,
        value: String,
    },
    And(Vec<QueryNode>),
    Or(Vec<QueryNode>),
    Select(Vec<String>),
    Sort {
        field: String,
        desc: bool,
    },
    Limit(i64),
    Unique(String),
    Group(String),
    Aggregate {
        agg: AggKind,
        field: String,
    },
}

fn parse_op(text: &str) -> QueryOp {
    match text {
        "==" => QueryOp::Eq,
        "!=" | "<>" | "not" => QueryOp::Ne,
        ">" => QueryOp::Gt,
        ">=" => QueryOp::Ge,
        "<" => QueryOp::Lt,
        "<=" => QueryOp::Le,
        "contains" => QueryOp::Contains,
        "startswith" | "startsWith" => QueryOp::StartsWith,
        "endswith" | "endsWith" => QueryOp::EndsWith,
        "matches" => QueryOp::Matches,
        "in" => QueryOp::In,
        "not in" | "notin" => QueryOp::NotIn,
        _ => QueryOp::Eq,
    }
}

fn parse_comparator(parts: &[&str]) -> QueryNode {
    if parts.len() < 3 {
        return QueryNode::Where {
            field: String::new(),
            op: QueryOp::Eq,
            value: String::new(),
        };
    }
    let field = parts[1].to_string();
    let mut op_text = parts[2];
    let mut index = 3;
    if op_text == "not" && parts.len() > 3 && parts[3] == "in" {
        op_text = "not in";
        index = 4;
    }
    let value = if index < parts.len() {
        parts[index..].join(" ")
    } else {
        String::new()
    };
    QueryNode::Where {
        field,
        op: parse_op(op_text),
        value,
    }
}

pub fn parse_query(expression: &str) -> Vec<QueryNode> {
    let mut result: Vec<QueryNode> = Vec::new();
    let mut pending: Option<QueryNode> = None;
    for raw in expression.split('|') {
        let stage = super::json::strip_space(raw);
        if stage.is_empty() {
            continue;
        }
        let parts: Vec<&str> = stage.split(' ').collect();
        let Some(&keyword) = parts.first() else {
            continue;
        };
        match keyword {
            "where" => {
                if let Some(node) = pending.take() {
                    result.push(node);
                }
                pending = Some(parse_comparator(&parts));
            }
            "and" | "or" => {
                if parts.len() >= 4 {
                    let predicate = parse_comparator(&parts);
                    pending = Some(match pending.take() {
                        None => predicate,
                        Some(existing) => {
                            if keyword == "and" {
                                QueryNode::And(vec![existing, predicate])
                            } else {
                                QueryNode::Or(vec![existing, predicate])
                            }
                        }
                    });
                }
            }
            "select" => {
                if let Some(node) = pending.take() {
                    result.push(node);
                }
                if parts.len() >= 2 {
                    let mut fields = Vec::new();
                    for item in parts[1].split(',') {
                        let value = super::json::strip_space(item);
                        if !value.is_empty() {
                            fields.push(value.to_string());
                        }
                    }
                    if !fields.is_empty() {
                        result.push(QueryNode::Select(fields));
                    }
                }
            }
            "sort" => {
                if let Some(node) = pending.take() {
                    result.push(node);
                }
                if parts.len() >= 2 {
                    let desc = parts.len() >= 3 && (parts[2] == "desc" || parts[2] == "DESC");
                    result.push(QueryNode::Sort {
                        field: parts[1].to_string(),
                        desc,
                    });
                }
            }
            "limit" => {
                if let Some(node) = pending.take() {
                    result.push(node);
                }
                if parts.len() >= 2
                    && let Ok(count) = parts[1].parse::<i64>()
                {
                    result.push(QueryNode::Limit(count));
                }
            }
            "unique" => {
                if let Some(node) = pending.take() {
                    result.push(node);
                }
                if parts.len() >= 2 {
                    result.push(QueryNode::Unique(parts[1].to_string()));
                }
            }
            "group" => {
                if let Some(node) = pending.take() {
                    result.push(node);
                }
                if parts.len() >= 2 {
                    result.push(QueryNode::Group(parts[1].to_string()));
                }
            }
            "count" => {
                if let Some(node) = pending.take() {
                    result.push(node);
                }
                result.push(QueryNode::Aggregate {
                    agg: AggKind::Count,
                    field: String::new(),
                });
            }
            "min" | "max" | "avg" => {
                if let Some(node) = pending.take() {
                    result.push(node);
                }
                if parts.len() >= 2 {
                    let agg = match keyword {
                        "min" => AggKind::Min,
                        "max" => AggKind::Max,
                        _ => AggKind::Avg,
                    };
                    result.push(QueryNode::Aggregate {
                        agg,
                        field: parts[1].to_string(),
                    });
                }
            }
            _ => {}
        }
    }
    if let Some(node) = pending.take() {
        result.push(node);
    }
    result
}
