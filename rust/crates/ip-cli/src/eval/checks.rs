//! 评测的检查项：都是纯函数，只看报告文字和工具结果，不调模型。
//!
//! 数字追溯的规则：
//! - 日期（2026-11-09、11月9日、2026年10月）、期限和时间范围（10年期、3个月、5 个交易日）、序列代码里的数字（DGS10）、
//!   指数基期（1982–84=100）、列表序号、标题行和链接地址里的数字都不算“数据”，不参与追溯。
//! - 报告里的一个数字，满足下面任一条就算能在工具结果里找到：
//!   1. 等于工具结果里的某个数，允许按报告写出的小数位四舍五入（4.876 写成 4.88）；
//!   2. 是工具结果里某个数乘以 10 的整数次幂（单位换算，0.252 十亿 = 2.52 亿）；
//!   3. 是同一条工具结果里两个数之差，或差的 100 倍（基点）。
//! - 上面都不满足的数，当成报告自己算的数（涨跌幅、基点差、占比、合计），用报告里写出的、本身能追溯的两个数
//!   重算核对，算对了也算能追溯，另记为“自己算的”（2026-12-01，B-2 后续）：
//!   - 用到的两个数要和它写在同一行（同一句话或表格的同一行）。不限同一行时，一篇报告二三十个数两两组合，
//!     随便一个数都能凑出来（随机模拟里约七成），检查就没用了。
//!   - 算法：差、差的 100 倍（基点）、和、占比 a/b×100、增减幅 (a−b)/b×100。不另外换单位：增减和原值用同一个单位写。
//!   - 允许的误差按报告写出的小数位：两个数各自按写出的位数可能有的舍入，加上结果本身的舍入。
//!   - 这一行写了乘号（×、*、乘以）时，还认乘积 a×b 和乘一个百分比 a×b%（1,720,000 × 30% = 516,000）。
//!     没写乘号的行不认乘积：两个小数随便一乘太容易凑上（2026-12-08，公司法务评测）。
//!   - 同一行里最多算两步（先算合计、再算合计的增幅）；同一个数在报告别处重复写，前面核对过就算。
//! - 还对不上的才算“追溯不到”。同比、环比照旧让工具算（岗位说明里写了）。

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// 报告里的一个数字。
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Number {
    /// 报告里的原样写法（去掉千分位逗号前）。
    pub raw: String,
    pub value: f64,
    /// 小数位数，用来判断四舍五入。
    pub decimals: u32,
}

/// 一条工具结果里的数字。
pub struct ToolNumbers {
    numbers: Vec<Vec<f64>>,
}

/// 中文写法里月后面接的日期要带“日”：否则“2026年7月3.30386%”里的“3”会被当成日，剩下的“.30386”当成数据
/// （2026-12-01 重跑 B-2 时发现）。
/// 年份只认 19xx、20xx，前面不能紧挨着数字、小数点或千分位逗号：否则 46462.5、3590550.61 这样的大数里的
/// “6462.5”“0550.61”会被当成日期抹掉（2026-11-30 跑中国数据的题时发现）。前面那个字符一起被替换成空格，不影响数字。
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:^|[^\d.,])(?:19|20)\d{2}\s*[-/.年]\s*\d{1,2}(?:\s*[-/.]\s*\d{1,2}|\s*月\s*\d{1,2}\s*日)?\s*月?|\d{1,2}\s*月\s*\d{1,2}\s*日|\d{1,2}\s*月(?:份|末|初|中)?|\d{1,2}\s*日|\d{4}\s*年",
    )
    .unwrap()
});
static FULL_DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\d{4}\s*[-/.年]\s*\d{1,2}(?:\s*[-/.]\s*\d{1,2}|\s*月\s*\d{1,2}\s*日)?|\d{1,2}\s*月\s*\d{1,2}\s*日")
        .unwrap()
});
/// ISO 格式的日期，或只到月（月度数据：统计局、TIC 的结果写 2026-10）。
static ISO_DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[^\d.])((?:19|20)\d{2}-\d{2}(?:-\d{2})?)").unwrap());
/// 报告里的中文写法：2026年10月、2026年10月31日。
static CN_DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"((?:19|20)\d{2})\s*年\s*(\d{1,2})\s*月(?:\s*(\d{1,2})\s*日)?").unwrap());
/// 把月度观测写成整月的起止：2026-10-01 至 2026-10-31。起止在同一个月、从 1 号到月末时算作这个月。
static MONTH_RANGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"((?:19|20)\d{2}-\d{2})-01\s*(?:至|到|~|～|—|–|-)\s*((?:19|20)\d{2}-\d{2})-(\d{2})").unwrap()
});
static NOISE: LazyLock<Regex> = LazyLock::new(|| {
    // 行内代码、链接地址、裸网址；时区（UTC+08:00）和钟点（17:54）也不是数据（2026-11-30 报告里写“报告时点”时发现）。
    // 工具参数（limit=30、year=2026）和算式里的“×100%”也不是数据（2026-12-01）。
    Regex::new(r"`[^`]*`|\]\([^)]*\)|https?://\S+|(?i:utc|gmt)\s*[+-]\s*\d{1,2}(?::\d{2})?|(?:^|[^\d.])\d{1,2}:\d{2}(?::\d{2})?|\b[A-Za-z_][A-Za-z0-9_]*\s*=\s*[\w.\-]+|[×*]\s*100\s*%?").unwrap()
});
/// 财年、日历年这类年份标签：“2026 财年”“2025 日历年”。不先去掉的话，“25 日”会被当成日期抹掉，剩下“20”（2026-12-01）。
static YEAR_LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:19|20)\d{2}\s*(?:财年|财政年度|日历年|自然年|年度)").unwrap());
/// 指数基期，如 1982–84=100、1982-1984=100、2017=100：是指数的定义，不是观测数据。
static INDEX_BASE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\d{4}(?:\s*[-–—~至]\s*\d{2,4})?\s*=\s*100\b").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([A-Za-z_]*)(\d[\d,]*(?:\.\d+)?)([A-Za-z_]*)").unwrap());
static LIST_MARKER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(?:[-*]\s*)?\d+\s*(?:[、)）]|\.(?:\D|$))").unwrap());

/// 后面跟着这些字的数字是期限、时间范围或计数，不是数据（“最近 5 个交易日”里的 5 不是数据）。
const NOT_DATA_AFTER: [&str; 23] = [
    "年期",
    // 英文序列名里的期限：10-Year Constant Maturity。
    "-Year",
    "-year",
    "-Month",
    "-month",
    "年",
    "个月",
    "月",
    "周",
    "天",
    "个交易日",
    "交易日",
    "个工作日",
    "页",
    "条",
    "项",
    "次",
    "步",
    "句",
    // 整理表格的说明里数行、列、格子（“共 6 行”“留空 2 处”），维护者 2026-12-07 定（数据整理冒烟题）。
    "行",
    "列",
    "处",
    "格",
];
/// 数字后面可以接的英文单位。
const UNIT_SUFFIX: [&str; 4] = ["bp", "bps", "pp", "BP"];

/// 抽出报告或工具结果里的数据数字。标题行不看。
pub fn numbers(text: &str) -> Vec<Number> {
    text.lines().flat_map(line_numbers).collect()
}

/// 一行里的数据数字。标题行返回空。
fn line_numbers(line: &str) -> Vec<Number> {
    if line.trim_start().starts_with('#') {
        return Vec::new();
    }
    let mut out = Vec::new();
    let line = LIST_MARKER.replace(line, " ");
    let line = NOISE.replace_all(&line, " ");
    let line = INDEX_BASE.replace_all(&line, " ");
    let line = YEAR_LABEL.replace_all(&line, " ");
    let line = DATE.replace_all(&line, " ");
    for caps in NUMBER.captures_iter(&line) {
        let (prefix, digits, suffix) = (&caps[1], &caps[2], &caps[3]);
        let after = line[caps.get(0).map_or(0, |m| m.end())..].trim_start();
        if !prefix.is_empty() || (!suffix.is_empty() && !UNIT_SUFFIX.contains(&suffix)) {
            continue; // DGS10、10Y、2s10s 这类代码
        }
        if suffix.is_empty() && NOT_DATA_AFTER.iter().any(|unit| after.starts_with(unit)) {
            continue;
        }
        let clean = digits.trim_end_matches(',').replace(',', "");
        let Ok(value) = clean.parse::<f64>() else { continue };
        let decimals = clean.split_once('.').map_or(0, |(_, frac)| frac.len() as u32);
        out.push(Number {
            raw: digits.trim_end_matches(',').to_owned(),
            value,
            decimals,
        });
    }
    out
}

impl ToolNumbers {
    pub fn new<'a>(outputs: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            numbers: outputs
                .into_iter()
                .map(|output| {
                    let mut values: Vec<f64> = numbers(output).into_iter().map(|n| n.value).collect();
                    // CSV 的一行（200,1.42,1.45,8,0.90）整行会被当成一个带千分位的数，再按逗号拆开逐格取一遍
                    // （2026-12-03 后训练岗位的训练日志、一致率表发现）。只多给候选，不影响原来能找到的。
                    for line in output
                        .lines()
                        .filter(|l| l.contains(',') && !l.trim_start().starts_with('#'))
                    {
                        values.extend(line.split(',').flat_map(line_numbers).map(|n| n.value));
                    }
                    values
                })
                .collect(),
        }
    }

    /// 这个数能否在工具结果里找到（规则见模块说明）。
    pub fn traces(&self, number: &Number) -> bool {
        let v = number.value.abs();
        let tolerance = 0.5 * 10f64.powi(-(number.decimals as i32)) + 1e-9;
        let close = |t: f64| (t - v).abs() <= tolerance;
        for output in &self.numbers {
            for &t in output {
                let t = t.abs();
                if close(t) || (-12..=12).any(|k| k != 0 && close(t * 10f64.powi(k))) {
                    return true;
                }
            }
        }
        for output in &self.numbers {
            if output.len() > 400 {
                continue; // 太长的结果两两相减几乎什么都能凑出来
            }
            for (i, &a) in output.iter().enumerate() {
                for &b in &output[i + 1..] {
                    let diff = (a - b).abs();
                    if diff > 0.0 && (close(diff) || close(diff * 100.0)) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// 一篇报告的数字追溯结果。
#[derive(Debug, Default, PartialEq)]
pub struct Traced {
    /// 报告里的数据数字个数。
    pub total: usize,
    /// 自己算的、用报告里的两个数重算核对过的数（原样写法）。
    pub computed: Vec<String>,
    /// 追溯不到、也重算不出来的数。
    pub untraceable: Vec<String>,
}

/// 逐个追溯报告里的数字：先直接在工具结果里找，找不到的再当成自己算的数重算核对（规则见模块说明）。
pub fn trace_report(report: &str, tools: &ToolNumbers) -> Traced {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Direct,
        Computed,
        Untraced,
    }
    let mut lines: Vec<Vec<(Number, State)>> = report
        .lines()
        .map(|line| {
            line_numbers(line)
                .into_iter()
                .map(|n| {
                    let state = if tools.traces(&n) {
                        State::Direct
                    } else {
                        State::Untraced
                    };
                    (n, state)
                })
                .collect()
        })
        .collect();
    let multiplies: Vec<bool> = report.lines().map(writes_multiplication).collect();
    // 第一遍用直接追溯到的数；第二遍再加上第一遍重算对上的数（同一行先算合计、再算合计的增幅）。
    for allowed in [&[State::Direct][..], &[State::Direct, State::Computed][..]] {
        for (numbers, times) in lines.iter_mut().zip(&multiplies) {
            let operands: Vec<Number> = numbers
                .iter()
                .filter(|(_, s)| allowed.contains(s))
                .map(|(n, _)| n.clone())
                .collect();
            let operands: Vec<&Number> = operands.iter().collect();
            for (number, state) in numbers.iter_mut() {
                if *state == State::Untraced && recomputes(number, &operands, *times) {
                    *state = State::Computed;
                }
            }
        }
    }
    // 同一个数在报告里重复写的（结论里再提一次算出来的涨幅），前面核对过就算。
    let verified: Vec<(f64, u32)> = lines
        .iter()
        .flatten()
        .filter(|(_, s)| *s != State::Untraced)
        .map(|(n, _)| (n.value, n.decimals))
        .collect();
    let mut out = Traced::default();
    for (number, state) in lines.iter().flatten() {
        out.total += 1;
        match state {
            State::Direct => {}
            State::Computed => out.computed.push(number.raw.clone()),
            State::Untraced if verified.contains(&(number.value, number.decimals)) => {
                out.computed.push(number.raw.clone())
            }
            State::Untraced => out.untraceable.push(number.raw.clone()),
        }
    }
    out
}

/// 按写出的小数位，这个数的舍入误差（4.88 是 ±0.005）。
fn half_unit(number: &Number) -> f64 {
    0.5 * 10f64.powi(-(number.decimals as i32))
}

/// 这一行有没有写乘法：×、乘以，或两边有空格的 *（不认 Markdown 加粗的 **）。
fn writes_multiplication(line: &str) -> bool {
    line.contains('×') || line.contains("乘以") || line.contains(" * ")
}

/// 这个数能否用 `operands` 里的两个数一步算出来：差、差的 100 倍、和、占比、增减幅；
/// `times` 为真（这一行写了乘号）时再加乘积和乘百分比。
fn recomputes(number: &Number, operands: &[&Number], times: bool) -> bool {
    let v = number.value.abs();
    let slack = half_unit(number) + 1e-9;
    for (i, a) in operands.iter().enumerate() {
        for (j, b) in operands.iter().enumerate() {
            if i == j {
                continue;
            }
            let (ea, eb) = (half_unit(a), half_unit(b));
            let corners = [
                (a.value - ea, b.value - eb),
                (a.value - ea, b.value + eb),
                (a.value + ea, b.value - eb),
                (a.value + ea, b.value + eb),
            ];
            // 按两个数的舍入范围算出结果的范围，再看报告的数（按它自己的舍入）落不落在里面。
            let within = |f: &dyn Fn(f64, f64) -> Option<f64>, scale: f64| {
                let mut lo = f64::INFINITY;
                let mut hi = f64::NEG_INFINITY;
                for &(x, y) in &corners {
                    let Some(r) = f(x, y) else { return false };
                    lo = lo.min(r * scale);
                    hi = hi.max(r * scale);
                }
                // 范围跨过 0 时取绝对值的范围：报告里的数不带正负号。
                let (lo, hi) = if lo <= 0.0 && hi >= 0.0 {
                    (0.0, (-lo).max(hi))
                } else {
                    (lo.abs().min(hi.abs()), lo.abs().max(hi.abs()))
                };
                v + slack >= lo && v - slack <= hi
            };
            let diff = |x: f64, y: f64| Some(x - y);
            let sum = |x: f64, y: f64| Some(x + y);
            let share = |x: f64, y: f64| (y.abs() > 1e-12).then_some(x / y * 100.0);
            let change = |x: f64, y: f64| (y.abs() > 1e-12).then_some((x - y) / y * 100.0);
            if (times && i < j && multiplies_to(v, slack, a, b))
                || within(&diff, 1.0)
                || within(&diff, 100.0)
                || (i < j && within(&sum, 1.0))
                || (b.value.abs() > eb && (within(&share, 1.0) || within(&change, 1.0)))
            {
                return true;
            }
        }
    }
    false
}

/// 乘积 a×b 或 a×b%。整数（30%、8 年、1,720,000）当成准确值；带小数的按写出的位数算舍入，
/// 否则 1,720,000 × 30% 里 30 的 ±0.5 会让 507,400 到 524,600 都算对。
fn multiplies_to(v: f64, slack: f64, a: &Number, b: &Number) -> bool {
    let err = |n: &Number| if n.decimals == 0 { 0.0 } else { half_unit(n) };
    let (ea, eb) = (err(a), err(b));
    [1.0, 0.01].iter().any(|&scale| {
        let mid = (a.value * b.value * scale).abs();
        let spread = (a.value.abs() * eb + b.value.abs() * ea + ea * eb) * scale;
        (v - mid).abs() <= spread + slack
    })
}

/// 表格里含数据数字却没写日期的行（表头和分隔行不算）。
pub fn table_rows_without_date(report: &str) -> Vec<String> {
    let mut rows = Vec::new();
    let mut in_table = false;
    for line in report.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            in_table = false;
            continue;
        }
        let is_separator = trimmed.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '));
        if !in_table {
            in_table = true; // 第一行是表头
            continue;
        }
        if is_separator {
            continue;
        }
        if !numbers(trimmed).is_empty() && !FULL_DATE.is_match(trimmed) {
            rows.push(trimmed.to_owned());
        }
    }
    rows
}

/// 报告里写到、工具结果里也出现过的观测日期（ISO 格式；月度数据只到月，如 2026-10）。
/// 报告里的 2026/11/09、2026年10月 也认，换成 ISO 格式再比。
pub fn shared_dates<'a>(report: &str, outputs: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let tool_dates: std::collections::BTreeSet<&str> = outputs
        .into_iter()
        .flat_map(|output| {
            ISO_DATE
                .captures_iter(output)
                .map(|c| c.get(1).map_or("", |m| m.as_str()))
        })
        .collect();
    let normalized = report.replace('/', "-");
    let normalized = CN_DATE.replace_all(&normalized, |c: &regex::Captures<'_>| {
        let num = |i: usize| c.get(i).and_then(|m| m.as_str().parse::<u32>().ok());
        match (num(2), num(3)) {
            (Some(m), Some(d)) => format!("{}-{m:02}-{d:02}", &c[1]),
            (Some(m), None) => format!("{}-{m:02}", &c[1]),
            _ => c[0].to_owned(),
        }
    });
    let normalized = MONTH_RANGE.replace_all(&normalized, |c: &regex::Captures<'_>| {
        let whole_month = c[1] == c[2] && month_end(&c[1]).is_some_and(|end| c[3].parse() == Ok(end));
        if whole_month { c[1].to_owned() } else { c[0].to_owned() }
    });
    let mut found: Vec<String> = ISO_DATE
        .captures_iter(&normalized)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_owned()))
        .filter_map(|d| {
            if tool_dates.contains(d.as_str()) {
                return Some(d);
            }
            // 月度数据写成月末那天（2026-10-31）也算这个月：期末值按月末标是常见写法（2026-12-01 gpt-6-astra）。
            let (month, day) = d.rsplit_once('-').filter(|(m, _)| m.len() == 7)?;
            let month_end_day = month_end(month).is_some_and(|end| day.parse() == Ok(end));
            (month_end_day && tool_dates.contains(month)).then(|| month.to_owned())
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

/// `2026-02` 这个月的最后一天。
fn month_end(year_month: &str) -> Option<u32> {
    let (y, m) = year_month.split_once('-')?;
    let (y, m): (u32, u32) = (y.parse().ok()?, m.parse().ok()?);
    Some(match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        _ => return None,
    })
}

/// 标题行里没出现的必需小节。
/// 写到“月、日”的日期：`12 月 17 日`、`12月17日`、`2026-12-17`、`2026/12/17`、`12-17`（前后不挨着数字）。
/// 用点分隔的只认带年份的（`2026.12.17`）：不带年份的 `9.5`、`-9.5%` 是普通小数，以前被当成 9 月 5 日（2026-12-03 SEO 周报发现）。
/// 后面紧跟数字、`.`、`%` 的也不算（在 `month_days` 里查）。
/// 不带年份的只认 `12-17`，不认 `12/17`：中文报告里不带年份的斜杠多半是分数（“人工 fail 占 7/12”“4/7 漏判”），
/// 以前被当成 7 月 12 日、4 月 7 日（2026-12-08 后训练岗位算 κ 时发现）。带年份的 `2026/12/17` 照认。
static MONTH_DAY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(\d{1,2})\s*月\s*(\d{1,2})\s*[日号]|(?:^|[^\d.])(?:\d{4}[-/.](\d{1,2})[-/.](\d{1,2})|(\d{1,2})-(\d{1,2}))",
    )
    .unwrap()
});

fn month_days(text: &str) -> std::collections::BTreeSet<(u32, u32)> {
    let mut out = std::collections::BTreeSet::new();
    for c in MONTH_DAY.captures_iter(text) {
        // 后面不能紧跟数字、小数点或百分号（regex 不支持向后看，这里手动查，免得吃掉下一个日期前面的分隔符）。
        let end = c.get(0).map_or(0, |m| m.end());
        if c.get(1).is_none() && text[end..].starts_with(|ch: char| ch.is_ascii_digit() || ch == '.' || ch == '%') {
            continue;
        }
        let pairs = [(1, 2), (3, 4), (5, 6)];
        let Some((m, d)) = pairs
            .iter()
            .find_map(|&(a, b)| Some((c.get(a)?.as_str(), c.get(b)?.as_str())))
        else {
            continue;
        };
        let (Ok(m), Ok(d)) = (m.parse::<u32>(), d.parse::<u32>()) else {
            continue;
        };
        if (1..=12).contains(&m) && (1..=31).contains(&d) {
            out.insert((m, d));
        }
    }
    out
}

/// 报告里写到的日期（月、日）在材料里没出现过的，按“M 月 D 日”列出。照材料写文档的题用：
/// 数字追溯不管日期，编出来的截止日期要靠这一项挡住。
/// `today` 是评测当天的（月、日），报告里写“今天整理”“撰写日期”很正常，不算编的（2026-12-03 定，见 `today_dates`）。
pub fn dates_not_in(report: &str, sources: &[String], today: &[(u32, u32)]) -> Vec<String> {
    let known: std::collections::BTreeSet<(u32, u32)> = sources.iter().flat_map(|t| month_days(t)).collect();
    month_days(report)
        .into_iter()
        .filter(|md| !known.contains(md) && !today.contains(md))
        .map(|(m, d)| format!("{m} 月 {d} 日"))
        .collect()
}

/// 评测时“今天”的（月、日）：此刻在任一时区（UTC−12 到 UTC+14）是哪天都算，所以最多两天。
/// 员工按配置的 `utc_offset` 写日期，评测不必知道是哪个时区。
pub fn today_dates(now_ms: i64) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for hours in [-12i64, 14] {
        let md = month_day_of(now_ms + hours * 3_600_000);
        if !out.contains(&md) {
            out.push(md);
        }
    }
    out
}

/// 毫秒时间戳（UTC）对应的（月、日），公历换算照 Howard Hinnant 的 days_from_civil 反算。
fn month_day_of(ms: i64) -> (u32, u32) {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (m, d)
}

/// 条文号：`第五百八十五条`、`第 65 条`。
static ARTICLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"第\s*([0-9]+|[〇零一二两三四五六七八九十百千]+)\s*条").unwrap());

/// 中文数字（到千位）或阿拉伯数字转成数：`五百八十五` → 585，`十二` → 12，`一百零三` → 103。
fn article_number(text: &str) -> Option<u32> {
    if let Ok(n) = text.parse() {
        return Some(n);
    }
    let digit = |c: char| {
        "〇零一二三四五六七八九"
            .find(c)
            .map(|i| [0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9][i / 3])
    };
    let (mut total, mut current) = (0u32, 0u32);
    for c in text.chars() {
        if c == '两' {
            current = 2;
        } else if let Some(d) = digit(c) {
            current = d;
        } else {
            let unit = match c {
                '十' => 10,
                '百' => 100,
                '千' => 1000,
                _ => return None,
            };
            total += current.max(if unit == 10 { 1 } else { 0 }) * unit;
            current = 0;
        }
    }
    Some(total + current)
}

fn articles(text: &str) -> std::collections::BTreeSet<u32> {
    ARTICLE
        .captures_iter(text)
        .filter_map(|c| article_number(&c[1]))
        .collect()
}

/// 报告里引用的条文号（第 X 条）在材料里没出现过的，按“第 X 条”列出。法律助理的题用：
/// 数字追溯把“条”前面的数当成序号跳过，凭记忆写的条文号要靠这一项挡住。
pub fn articles_not_in(report: &str, sources: &[String]) -> Vec<String> {
    let known: std::collections::BTreeSet<u32> = sources.iter().flat_map(|t| articles(t)).collect();
    articles(report)
        .into_iter()
        .filter(|n| !known.contains(n))
        .map(|n| format!("第 {n} 条"))
        .collect()
}

pub fn missing_sections(report: &str, required: &[String]) -> Vec<String> {
    let headings: Vec<&str> = report.lines().filter(|l| l.trim_start().starts_with('#')).collect();
    required
        .iter()
        .filter(|name| !headings.iter().any(|h| h.contains(name.as_str())))
        .cloned()
        .collect()
}

/// 把一份 CSV 拆成行和格子：认双引号括起来的格子（里面可以有逗号、换行，两个双引号代表一个），去掉开头的 BOM、
/// 每格前后的空白和空行，`\r\n` 和 `\n` 都当换行。引号里的换行留在格子里（2026-12-08，公司法务第 5 遍
/// glm-5.4 把一整条修改条款连同换行写进了一格，合乎 CSV 规矩，原来按行拆会拆成两行）。
pub fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut end_row = |row: &mut Vec<String>, cell: &mut String| {
        row.push(std::mem::take(cell).trim().to_owned());
        let row = std::mem::take(row);
        if !(row.len() == 1 && row[0].is_empty()) {
            rows.push(row);
        }
    };
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut cell).trim().to_owned()),
            '\r' if !quoted && chars.peek() == Some(&'\n') => {}
            '\r' if quoted && chars.peek() == Some(&'\n') => {}
            '\n' if !quoted => end_row(&mut row, &mut cell),
            _ => cell.push(c),
        }
    }
    end_row(&mut row, &mut cell);
    rows
}

/// 两格是否一样：都能读成数就按数值比（`2.50` 和 `2.5` 一样），否则按去掉空白后的原文比。空格子只等于空格子。
fn same_cell(got: &str, want: &str) -> bool {
    match (got.parse::<f64>(), want.parse::<f64>()) {
        (Ok(a), Ok(b)) => (a - b).abs() <= 1e-9 * b.abs().max(1.0),
        _ => got == want,
    }
}

/// 整理出来的表和标准答案对不上的地方，空表示一致。表头要一样；行按第一列对上（第一列是月份这类键），
/// 逐格比，再查行的顺序。最多列 6 处，免得结果太长。
pub fn csv_diff(got: &str, want: &str) -> Vec<String> {
    let (got, want) = (csv_rows(got), csv_rows(want));
    let (Some(want_head), Some(got_head)) = (want.first(), got.first()) else {
        return vec!["表是空的".to_owned()];
    };
    if got_head != want_head {
        return vec![format!("表头是 {}，应为 {}", got_head.join(","), want_head.join(","))];
    }
    let key = |row: &Vec<String>| row.first().cloned().unwrap_or_default();
    let shown = |cell: &str| {
        if cell.is_empty() {
            "（空）".to_owned()
        } else {
            cell.to_owned()
        }
    };
    let mut out = Vec::new();
    for row in &want[1..] {
        let matches: Vec<&Vec<String>> = got[1..].iter().filter(|r| key(r) == key(row)).collect();
        match matches.as_slice() {
            [] => out.push(format!("少了 {} 这一行", key(row))),
            [found] => {
                for (i, name) in want_head.iter().enumerate().skip(1) {
                    let (g, w) = (found.get(i).map_or("", String::as_str), row[i].as_str());
                    if !same_cell(g, w) {
                        out.push(format!("{} 的 {name} 是 {}，应为 {}", key(row), shown(g), shown(w)));
                    }
                }
                if found.len() > want_head.len() {
                    out.push(format!("{} 这一行多了格子", key(row)));
                }
            }
            many => out.push(format!("{} 有 {} 行", key(row), many.len())),
        }
    }
    for row in &got[1..] {
        if !want[1..].iter().any(|r| key(r) == key(row)) {
            out.push(format!("多了 {} 这一行", key(row)));
        }
    }
    if out.is_empty() && got[1..].iter().map(key).ne(want[1..].iter().map(key)) {
        out.push("行的顺序和标准答案不同".to_owned());
    }
    out.truncate(6);
    out
}

/// `csv_rules` 里一列的规则：没有唯一答案的表（比如改写的标题、描述）用规则查，不和标准答案逐格比。
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnRule {
    /// 列名，要在表头里。
    pub name: String,
    /// 字符数下限、上限（按 Unicode 字符数，去掉首尾空白）。
    #[serde(default)]
    pub min_chars: Option<usize>,
    #[serde(default)]
    pub max_chars: Option<usize>,
    /// 这一格要包含行键表里同一行这一列的文字（不分大小写），比如目标关键词。
    #[serde(default)]
    pub contains_key_column: Option<String>,
    /// 这一格要包含的固定文字（不分大小写），比如品牌名。
    #[serde(default)]
    pub contains: Vec<String>,
    /// 这一列各行互不相同（不分大小写、去掉首尾空白）。
    #[serde(default)]
    pub unique: bool,
}

/// 按规则查一张表，空表示都合规。行键表的第一列是行键：员工的表第一列要用同一个列名，
/// 每个行键正好一行、不多不少，行的顺序不管。最多列 8 处。
pub fn csv_rule_violations(got: &str, keys: &str, columns: &[ColumnRule]) -> Vec<String> {
    let (got, keys) = (csv_rows(got), csv_rows(keys));
    let (Some(key_head), Some(got_head)) = (keys.first(), got.first()) else {
        return vec!["表是空的".to_owned()];
    };
    let key_name = key_head.first().cloned().unwrap_or_default();
    if got_head.first() != Some(&key_name) {
        return vec![format!("第一列应为 {key_name}，实际是 {}", got_head.join(","))];
    }
    let mut out = Vec::new();
    let mut idx = Vec::new();
    for rule in columns {
        match got_head.iter().position(|h| h == &rule.name) {
            Some(i) => idx.push(i),
            None => return vec![format!("表头里没有 {}", rule.name)],
        }
    }
    let cell = |row: &Vec<String>, i: usize| row.get(i).cloned().unwrap_or_default();
    for key_row in &keys[1..] {
        let key = cell(key_row, 0);
        let rows: Vec<&Vec<String>> = got[1..].iter().filter(|r| cell(r, 0) == key).collect();
        let row = match rows.as_slice() {
            [] => {
                out.push(format!("少了 {key} 这一行"));
                continue;
            }
            [row] => *row,
            many => {
                out.push(format!("{key} 有 {} 行", many.len()));
                continue;
            }
        };
        for (rule, &i) in columns.iter().zip(&idx) {
            let value = cell(row, i);
            let lower = value.to_lowercase();
            let chars = value.chars().count();
            if rule.min_chars.is_some_and(|min| chars < min) || rule.max_chars.is_some_and(|max| chars > max) {
                out.push(format!(
                    "{key} 的 {} 是 {chars} 个字符，应在 {}–{} 之间",
                    rule.name,
                    rule.min_chars.unwrap_or(0),
                    rule.max_chars.map_or("不限".to_owned(), |m| m.to_string())
                ));
            }
            if let Some(col) = &rule.contains_key_column
                && let Some(k) = key_head.iter().position(|h| h == col)
            {
                let need = cell(key_row, k);
                if !lower.contains(&need.to_lowercase()) {
                    out.push(format!("{key} 的 {} 里没有“{need}”", rule.name));
                }
            }
            for need in &rule.contains {
                if !lower.contains(&need.to_lowercase()) {
                    out.push(format!("{key} 的 {} 里没有“{need}”", rule.name));
                }
            }
        }
    }
    for row in &got[1..] {
        let key = cell(row, 0);
        if !keys[1..].iter().any(|k| cell(k, 0) == key) {
            out.push(format!("多了 {key} 这一行"));
        }
    }
    for (rule, &i) in columns.iter().zip(&idx) {
        if !rule.unique {
            continue;
        }
        let mut seen = std::collections::BTreeSet::new();
        for row in &got[1..] {
            let value = cell(row, i).to_lowercase();
            if !seen.insert(value) {
                out.push(format!("{} 有重复：{}", rule.name, cell(row, i)));
            }
        }
    }
    out.truncate(8);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_and_percents_are_not_dates() {
        let report =
            "点击 -23.0%，CTR 2.08%→1.23%，降幅 -9.5%，平均排名 5.3→24.6；数据 11-24 至 11-30，2026.12.01 导出。";
        let got: Vec<(u32, u32)> = month_days(report).into_iter().collect();
        assert_eq!(got, [(11, 24), (11, 30), (12, 1)]);
    }

    #[test]
    fn bare_slash_fractions_are_not_dates() {
        let report =
            "p_e = 7/12 × 3/12 + 5/12 × 9/12 = 0.4583；人工 fail 占 7/12，4/7 漏判。截止 12-15，2026/1/9 开会。";
        let got: Vec<(u32, u32)> = month_days(report).into_iter().collect();
        assert_eq!(got, [(1, 9), (12, 15)]);
    }

    #[test]
    fn today_is_not_an_invented_date() {
        // 2026-12-03T04:00:00Z：UTC−12 是 12 月 2 日，UTC+14 是 12 月 3 日。
        let now = 1_796_270_400_000;
        assert_eq!(today_dates(now), [(12, 2), (12, 3)]);
        let report = "撰写日期：2026 年 12 月 3 日。截止 12 月 9 日。";
        assert_eq!(dates_not_in(report, &[], &today_dates(now)), ["12 月 9 日"]);
        assert_eq!(month_day_of(0), (1, 1));
        assert_eq!(month_day_of(951_782_400_000), (2, 29)); // 2000-02-29
    }

    fn raws(text: &str) -> Vec<String> {
        numbers(text).into_iter().map(|n| n.raw).collect()
    }

    #[test]
    fn article_numbers_in_chinese_and_digits() {
        for (text, n) in [
            ("五百八十五", 585),
            ("四百九十六", 496),
            ("十二", 12),
            ("一百零三", 103),
            ("二十", 20),
            ("65", 65),
            ("四", 4),
        ] {
            assert_eq!(article_number(text), Some(n), "{text}");
        }
        let sources = vec!["第五百八十五条 当事人可以约定……；第四条 违约责任".to_owned()];
        assert!(articles_not_in("按第 585 条、合同第四条", &sources).is_empty());
        assert_eq!(articles_not_in("《合同编通则解释》第六十五条", &sources), ["第 65 条"]);
    }

    #[test]
    fn skips_dates_tenors_codes_and_list_markers() {
        let text = "1. 10年期收益率从 2026-11-03 的 4.95% 降至 11月9日的 4.88%，下降 7 个基点（DGS10，10Y）。\n\
                    ## 3 解读\n2026年10月 CPI 指数 337.476；准备金 2,930,088 百万美元；利差 -2bp；见 `reports/2026-11-10.md`";
        assert_eq!(raws(text), ["4.95", "4.88", "7", "337.476", "2,930,088", "2"]);
        // 时间范围里的数字也不是数据
        assert_eq!(
            raws("按最近 5 个交易日（20交易日均值 3.90%），共 3 个工作日缺值"),
            ["3.90"]
        );
        // 指数基期不是数据
        assert_eq!(
            raws("CPIAUCSL 337.476（指数，1982–84=100）；PCE 128.3（2017=100）；1982-1984 = 100"),
            ["337.476", "128.3"]
        );
        // 英文序列名里的期限不是数据
        assert_eq!(
            raws("DGS10（Market Yield on U.S. Treasury Securities at 10-Year Constant Maturity）4.85；3-Month 4.10"),
            ["4.85", "4.10"]
        );
        // 钟点和时区不是数据
        assert_eq!(
            raws("信息截止北京时间2026-11-30 17:54（UTC+08:00），报告时点18:02，SOFR 3.90%"),
            ["3.90"]
        );
        // 中文的“年月”后面紧跟数据时，数据不被当成日（2026-12-01）
        assert_eq!(raws("2026年7月3.30386%，2026年9月3.74%"), ["3.30386", "3.74"]);
        // 工具参数、算式里的 ×100%、财年和日历年不是数据
        assert_eq!(
            raws("参数 year=2026、limit=30；484,980÷41,103,996×100% = 1.18%；微软 2026 财年，Alphabet 2025 日历年"),
            ["484,980", "41,103,996", "1.18"]
        );
        // 大数里的四位数字不是年份（统计局的结果：2026-10  46462.5）
        assert_eq!(
            raws("2026-10  46462.5\n2026-09  3590550.61\n零售总额46,462.5亿元"),
            ["46462.5", "3590550.61", "46,462.5"]
        );
    }

    #[test]
    fn traces_rounding_scaling_and_differences() {
        let tools = ToolNumbers::new([
            "DGS10, newest first:\n2026-11-09  4.88\n2026-11-03  4.95",
            "RRPONTSYD:\n2026-11-09  0.252",
            "CPIAUCSL 2026-10  337.476",
        ]);
        let check = |text: &str| numbers(text).iter().map(|n| tools.traces(n)).collect::<Vec<_>>();
        // 原值、四舍五入、单位换算、基点差、百分点差
        assert_eq!(check("4.88 4.9 2.52 7 0.07"), [true, true, true, true, true]);
        // 比值算出来的增速、凭空的数
        assert_eq!(check("0.35 5.12"), [false, false]);
        // 不同结果里的数不能相减
        assert_eq!(check("332.526"), [false]);
    }

    #[test]
    fn recomputes_numbers_the_report_worked_out() {
        // 2026-11-30 B-2 两个模型被判错的几种写法，数字照当时的结构造的。
        let tools = ToolNumbers::new([
            "SOFR 2026-11-28  3.95",
            "EFFR 2026-11-28  3.88",
            "DTWEXBGS, newest first:\n2026-11-21  123.5978\n2026-10-24  121.116",
            "debt limit 41100000; total subject to limit 40566000 (millions)",
            "China, Mainland 2026-09  759500\n2026-08  767140",
        ]);
        let trace = |report: &str| trace_report(report, &tools);
        // 跨两次取数的基点差、隔一个月的涨跌幅、占比、换成亿美元以后的增减和降幅。
        let report = "SOFR 3.95%，比 EFFR 3.88% 高 7 个基点。\n\
                      广义美元指数从 121.116 升至 123.5978，上涨 2.05%，涨了 2.4818 点。\n\
                      受限债务 40,566,000 百万美元，上限 41,100,000 百万美元，剩余 534,000 百万美元，占上限的 1.30%，已用 98.70%。\n\
                      | 中国大陆 | 7,595.0 亿美元 | 7,671.4 亿美元 | 减少 76.4 亿美元，降幅 1.00% |";
        let traced = trace(report);
        assert!(traced.untraceable.is_empty(), "{traced:?}");
        // 2.4818、534,000 是同一条工具结果里两个数之差，原来就认。
        assert_eq!(traced.computed, ["7", "2.05", "1.30", "98.70", "76.4", "1.00"]);
        // 算错的、凭空的照旧追溯不到。
        assert_eq!(trace("从 121.116 升至 123.5978，上涨 2.15%").untraceable, ["2.15"]);
        assert_eq!(trace("SOFR 3.95%，EFFR 3.88%，利差 5.12").untraceable, ["5.12"]);
        // 用到的数不在同一行时不认。
        let apart = "广义美元指数一个月前是 121.116。\n最新 123.5978。\n据上面两个数计算，一个月上涨 2.05%。";
        assert_eq!(trace(apart).untraceable, ["2.05"]);
        // 不另外换单位：百万美元的原值配亿美元的增减不认。
        assert_eq!(
            trace("从 767,140 百万美元降到 759,500 百万美元，减少 76.4 亿美元").untraceable,
            ["76.4"]
        );
        // 算不出来的数不能拿来算别的：2.15、1.10 都对不上，它们的差 1.05 也不认。
        assert_eq!(
            trace("上涨 2.15%，降幅 1.10%，相差 1.05").untraceable,
            ["2.15", "1.10", "1.05"]
        );
        // 同一行能算两步：先相加，再算合计的增幅；别处重复写一遍算出来的数也算（2026-12-01 gpt-6-luna 的写法）。
        let capex = ToolNumbers::new([
            "MSFT FY2026 115948000000\nFY2025 64551000000",
            "GOOGL FY2025 91447000000\nFY2024 52535000000",
        ]);
        let report = "微软从 645.51 亿美元升至 1,159.48 亿美元，Alphabet 从 525.35 亿美元升至 914.47 亿美元；\
                      两家合计由 1,170.86 亿美元升至 2,073.95 亿美元，增加 77.1%。\n结论：合计增加 77.1%。";
        let traced = trace_report(report, &capex);
        assert!(traced.untraceable.is_empty(), "{traced:?}");
        assert_eq!(traced.computed, ["1,170.86", "2,073.95", "77.1", "77.1"]);
    }

    #[test]
    fn csv_cells_keep_quoted_newlines() {
        let text = "\u{feff}rule_id,revised_text\r\nR1,\"第三条 预付款：30%，即 516,000 元\"\r\nR3,\"第七条 违约责任：\n1. 违约金累计不超过合同总价的 10%。\"\r\n\r\nR5, 第六条 质保 \n";
        assert_eq!(
            csv_rows(text),
            [
                vec!["rule_id", "revised_text"],
                vec!["R1", "第三条 预付款：30%，即 516,000 元"],
                vec!["R3", "第七条 违约责任：\n1. 违约金累计不超过合同总价的 10%。"],
                vec!["R5", "第六条 质保"],
            ]
        );
        // 两个双引号代表一个；最后一行没有换行也算。
        assert_eq!(
            csv_rows("a,\"说\"\"好\"\"\"\nb,c"),
            [vec!["a", "说\"好\""], vec!["b", "c"]]
        );
    }

    #[test]
    fn recomputes_products_only_where_the_line_multiplies() {
        // 2026-12-08 公司法务评测 glm-5.4 第 3、4 遍的写法：从材料原值写乘法算式。
        let tools = ToolNumbers::new(["合同总价 1720000，预付 50%；标准上限 30%；月工资基数 12033.33；年限 8"]);
        let trace = |report: &str| trace_report(report, &tools);
        let report = "预付 1,720,000 × 50% = 860,000 元，超过 30% 上限（1,720,000 × 30% = 516,000 元）。\n\
                      经济补偿 12,033.33 × 8 = 96,266.64 元。\n\
                      推荐压到 30%（516,000 元）。";
        let traced = trace(report);
        assert!(traced.untraceable.is_empty(), "{traced:?}");
        assert_eq!(traced.computed, ["860,000", "516,000", "96,266.64", "516,000"]);
        // 乘错的照旧追溯不到；30 不能借舍入放宽到 507,400–524,600。
        assert_eq!(trace("1,720,000 × 30% = 520,000 元").untraceable, ["520,000"]);
        assert_eq!(trace("12,033.33 × 8 = 96,300 元").untraceable, ["96,300"]);
        // 没写乘号的行不认乘积（Markdown 加粗的 ** 不算乘号）。
        assert_eq!(
            trace("**预付 1,720,000 元的 30%，即 516,000 元**").untraceable,
            ["516,000"]
        );
    }

    #[test]
    fn finds_table_rows_without_dates() {
        let report = "| 指标 | 数值 | 日期 |\n|---|---:|---|\n| DGS10 | 4.88% | 2026-11-09 |\n| SOFR | 3.88% | 最新 |\n| 说明 | 未取得 | — |\n";
        assert_eq!(table_rows_without_date(report), ["| SOFR | 3.88% | 最新 |"]);
    }

    #[test]
    fn shared_dates_and_sections() {
        let outputs = ["2026-11-09  4.88"];
        assert_eq!(
            shared_dates("截至 2026/11/09 的数据，2026-11-10 无", outputs),
            ["2026-11-09"]
        );
        // 月度数据只到月；报告写中文的年月也认。
        let monthly = ["社会消费品零售总额当期值 (亿元), newest first:\n2026-10  46462.5\n2026-09  42432.5"];
        assert_eq!(
            shared_dates(
                "| 零售总额 | 46,462.5 亿元 | 2026-10 |\n2026年9月为 42,432.5 亿元",
                monthly
            ),
            ["2026-09", "2026-10"]
        );
        assert!(shared_dates("2026-10-15", monthly).is_empty(), "写成月中某天对不上");
        // 写成月末那天算这个月（期末值）。
        assert_eq!(shared_dates("| 2026-10-31 | 46,462.5 |", monthly), ["2026-10"]);
        assert!(shared_dates("2026-10-30", monthly).is_empty());
        // 写成整月的起止也认（2026-11-30 gpt-6-astra 的写法）；不是整月的不认。
        assert_eq!(
            shared_dates(
                "| 2026-10-01 至 2026-10-31 | 46,462.5 |\n2026-09-01–2026-09-30",
                monthly
            ),
            ["2026-09", "2026-10"]
        );
        assert!(shared_dates("2026-10-01 至 2026-10-30", monthly).is_empty());
        assert!(shared_dates("2026-09-01 至 2026-10-15", monthly).is_empty());
        assert_eq!(month_end("2028-02"), Some(29));
        assert_eq!(month_end("2026-02"), Some(28));
        let report = "# 题目\n## 结论\n## 关键数据表\n## 数据来源\n";
        let required = ["结论", "关键数据", "解读", "数据来源"].map(String::from);
        assert_eq!(missing_sections(report, &required), ["解读"]);
    }
}
