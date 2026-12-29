//! Charts and tables. Thin marks, quiet lines behind them, one axis, and every number under the pointer. What a chart
//! shows is also there as words and as a table, so nobody has to tell colours apart to read it.

use rune::{Color, El, LineCap, StrokeStyle, col, el, row, text};
use rune::Shape as Lines;

use super::Tint;
use super::number::{Format, ticks};
use crate::theme::{self, Theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Line,
    Area,
    /// Beside each other.
    Bar,
    /// On top of each other.
    Stacked,
    /// Lying down, with the name in front, for names rather than days.
    Rank,
    Pie,
    /// Each step under the one before it.
    Funnel,
    /// Days or hours by something, darker for more.
    Heat,
    /// Only the line, beside a number.
    Spark,
    /// How far something is.
    Meter,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub name: String,
    pub values: Vec<Option<f64>>,
    pub tint: Tint,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub mark: Mark,
    pub labels: Vec<String>,
    pub series: Vec<Series>,
    pub format: Format,
    pub high: f32,
    pub target: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// And whether it holds numbers, which stand on the right.
    pub heads: Vec<(String, bool)>,
    pub rows: Vec<Vec<String>>,
    /// So many more were left out.
    pub more: usize,
}

const AXIS: f32 = 22.0;
/// More points than this can't be told apart, and a drawing of them is slow.
pub const MOST_POINTS: usize = 400;
pub const MOST_SERIES: usize = 8;
pub const MOST_ROWS: usize = 200;

/// About how wide words of the small size are.
fn wide(s: &str) -> f32 {
    s.chars().map(|c| if c.is_ascii_digit() { 7.6 } else if matches!(c, 'i' | 'l' | '.' | ',' | ' ' | '\'') { 3.8 } else if c.is_ascii_uppercase() || matches!(c, 'm' | 'w') { 9.2 } else if c as u32 > 0x2e80 { 13.0 } else { 7.1 }).sum()
}

fn small(t: Theme, s: impl Into<String>) -> El {
    text(s.into()).font(theme::UI_SMALL).color(t.soft)
}

fn swatch(t: Theme, c: Tint) -> El {
    el().size(9.0, 9.0).radius(2.5).fill(c.color(t))
}

impl Chart {
    pub fn new(mark: Mark) -> Chart {
        Chart { mark, labels: Vec::new(), series: Vec::new(), format: Format::Plain, high: 180.0, target: None }
    }

    /// Nothing in it to draw.
    pub fn empty(&self) -> bool {
        !self.series.iter().any(|s| s.values.iter().any(Option::is_some))
    }

    fn at(&self, s: usize, i: usize) -> Option<f64> {
        self.series.get(s)?.values.get(i).copied().flatten().filter(|v| v.is_finite())
    }

    fn len(&self) -> usize {
        self.series.iter().map(|s| s.values.len()).max().unwrap_or(0)
    }

    fn name(&self, i: usize) -> &str {
        self.labels.get(i).map_or("", String::as_str)
    }

    /// What is at one place, a line for each series.
    fn tip(&self, i: usize) -> String {
        let one = self.series.len() == 1;
        let mut out = vec![self.name(i).to_owned()];
        out.extend((0..self.series.len()).filter_map(|s| Some((s, self.at(s, i)?))).map(|(s, v)| if one { self.format.write(v) } else { format!("{}  {}", self.series[s].name, self.format.write(v)) }));
        out.retain(|x| !x.is_empty());
        out.join("\n")
    }

    /// In a sentence: what there is, and the ends of it.
    pub fn words(&self) -> String {
        let names = if self.series.len() > 1 || self.labels.is_empty() { self.series.iter().map(|s| s.name.as_str()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ") } else { String::new() };
        let n = self.len();
        let each: Vec<String> = if n <= 12 { (0..n).map(|i| self.tip(i).replace('\n', " ")).collect() } else { vec![self.tip(0).replace('\n', " "), "\u{2026}".into(), self.tip(n - 1).replace('\n', " ")] };
        [names, each.join(", ")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(": ")
    }

    /// The same as rows and columns.
    pub fn table(&self) -> Table {
        let mut heads = vec![(String::new(), false)];
        heads.extend(self.series.iter().map(|s| (s.name.clone(), true)));
        let rows = (0..self.len().min(MOST_ROWS)).map(|i| std::iter::once(self.name(i).to_owned()).chain((0..self.series.len()).map(|s| self.at(s, i).map_or_else(|| "\u{2013}".into(), |v| self.format.write(v)))).collect()).collect();
        Table { heads, rows, more: self.len().saturating_sub(MOST_ROWS) }
    }

    fn span(&self) -> (f64, f64) {
        let n = self.len();
        let all: Vec<f64> = if self.mark == Mark::Stacked {
            (0..n).flat_map(|i| {
                let v = || (0..self.series.len()).filter_map(|s| self.at(s, i));
                [v().filter(|v| *v > 0.0).sum(), v().filter(|v| *v < 0.0).sum()]
            }).collect()
        } else {
            (0..self.series.len()).flat_map(|s| (0..n).filter_map(move |i| self.at(s, i))).collect()
        };
        let all = || all.iter().copied().chain(self.target);
        let (lo, hi) = (all().fold(f64::INFINITY, f64::min), all().fold(f64::NEG_INFINITY, f64::max));
        if !lo.is_finite() {
            return (0.0, 1.0);
        }
        // A small line is about its shape. Everything else stands on zero, or its size would lie.
        if self.mark == Mark::Spark {
            return if hi > lo && (hi - lo).is_finite() { (lo, hi) } else if hi > lo { (lo / 2.0, hi / 2.0) } else { (lo - 1.0, hi + 1.0) };
        }
        // A rate that moves between 1.06 and 1.07 is a flat line from zero. A line has no size that could lie, so it may
        // start higher when all of it is far away from zero.
        if self.mark == Mark::Line && lo > 0.0 && hi > lo && hi - lo < hi * 0.3 {
            return (lo, hi);
        }
        let (lo, hi) = (lo.min(0.0), hi.max(0.0));
        if hi > lo { (lo, hi) } else { (0.0, 1.0) }
    }

    /// About how tall it is, until it has been laid out.
    pub fn tall(&self, w: f32) -> f32 {
        let legend = if self.series.len() > 1 { 30.0 } else { 0.0 };
        match self.mark {
            Mark::Spark => self.high,
            Mark::Meter => 8.0,
            Mark::Pie => { let size = self.high.min(w * 0.44).max(90.0); let names = self.len() as f32 * 27.0; if w < 300.0 { size + 12.0 + names } else { size.max(names) } }
            Mark::Rank | Mark::Funnel => self.len() as f32 * 30.0 - 4.0,
            Mark::Heat => self.series.len() as f32 * 24.0 + AXIS,
            _ => legend + self.high + AXIS + if self.target.is_some() { 24.0 } else { 0.0 },
        }
    }

    pub fn view(&self, t: Theme, w: f32) -> El {
        let e = match self.mark {
            Mark::Spark => self.spark(t),
            Mark::Meter => self.meter(t),
            Mark::Pie => self.pie(t, w),
            Mark::Rank | Mark::Funnel => self.lying(t, w),
            Mark::Heat => self.heat(t, w),
            _ => self.standing(t, w),
        };
        e.role("img").label(self.words())
    }

    fn spark(&self, t: Theme) -> El {
        let (lo, hi) = self.span();
        let v: Vec<f64> = self.series.first().map(|s| s.values.iter().flatten().copied().collect()).unwrap_or_default();
        let c = self.series.first().map_or(Tint::Series(0), |s| s.tint).color(t);
        let paper = t.paper;
        el().w_full().h(self.high).shape_with(move |[w, h], _| {
            let at = |i: usize| [4.0 + (w - 8.0) * i as f32 / (v.len() - 1).max(1) as f32, 4.0 + (h - 8.0) * (1.0 - ((v[i] - lo) / (hi - lo)).clamp(0.0, 1.0) as f32)];
            if v.len() < 2 { return Lines::new() }
            let p: Vec<[f32; 2]> = (0..v.len()).map(at).collect();
            let last = p[p.len() - 1];
            let mut under = p.clone();
            under.extend([[last[0], h], [p[0][0], h]]);
            Lines::new().fill(under, c.alpha(0.10)).stroke(p, 2.0, c).rounded_rect([last[0] - 4.5, last[1] - 4.5, 9.0, 9.0], 4.5, paper).rounded_rect([last[0] - 3.0, last[1] - 3.0, 6.0, 6.0], 3.0, c)
        })
    }

    fn meter(&self, t: Theme) -> El {
        let c = self.series.first().map_or(Tint::Series(0), |s| s.tint).color(t);
        let all = self.target.filter(|x| *x > 0.0).unwrap_or(1.0);
        let k = self.at(0, 0).map_or(0.0, |v| (v / all).clamp(0.0, 1.0)) as f32;
        el().w_full().h(8.0).radius(4.0).fill(c.alpha(0.18)).shape_with(move |[w, h], _| if k <= 0.0 { Lines::new() } else { Lines::new().rounded_rect([0.0, 0.0, (w * k).max(h), h], h / 2.0, c) })
    }

    fn legend(&self, t: Theme) -> Option<El> {
        (self.series.len() > 1).then(|| row().w_full().flex_wrap().gap(14.0).pb(10.0).children(self.series.iter().map(|s| row().gap(6.0).items_center().child(swatch(t, s.tint)).child(small(t, s.name.clone())))))
    }

    /// Lines, areas and bars: days along the bottom, and an axis on the left.
    fn standing(&self, t: Theme, w: f32) -> El {
        let n = self.len();
        let (lo, hi) = self.span();
        let steps = ticks(lo, hi, if self.high < 130.0 { 2 } else { 4 });
        let (lo, hi) = (steps[0], steps[steps.len() - 1]);
        // So far apart, or so far from zero, that there are no steps: then it is only a line.
        let (lo, hi) = if hi > lo && (hi - lo).is_finite() { (lo, hi) } else if (lo + 1.0) > lo { (lo, lo + 1.0) } else { (0.0, 1.0) };
        let names: Vec<String> = steps.iter().map(|v| self.format.short(*v)).collect();
        let left = names.iter().map(|s| wide(s)).fold(0.0, f32::max).ceil() + 10.0;
        let high = self.high;
        let up = move |v: f64| ((hi - v) / (hi - lo)).clamp(-1.0, 2.0) as f32;
        let plot = (w - left).max(40.0);
        let slot = plot / n.max(1) as f32;
        let axis = el().w(left).h(high).children(steps.iter().zip(&names).map(|(v, s)| el().absolute(0.0, high * up(*v) - 9.5).w(left - 10.0).child(row().w_full().justify_end().child(small(t, s.clone())))));

        let values: Vec<Vec<Option<f64>>> = (0..self.series.len()).map(|s| (0..n).map(|i| self.at(s, i)).collect()).collect();
        let tints: Vec<Color> = self.series.iter().map(|s| s.tint.color(t)).collect();
        let (mark, target, paper, soft, hair) = (self.mark, self.target, t.paper, t.soft, t.hair);
        let base = 0f64.max(lo).min(hi);
        let marks = move |[w, h]: [f32; 2], _: f32| {
            let mut out = Lines::new();
            for v in &steps {
                let y = (h * up(*v)).round();
                out = out.rect([0.0, y - 0.5, w, 1.0], if (*v - base).abs() < 1e-12 { soft.alpha(0.45) } else { hair });
            }
            let slot = w / n.max(1) as f32;
            let x = |i: usize| slot * (i as f32 + 0.5);
            let bar = |out: Lines, x: f32, wide: f32, a: f64, b: f64, c: Color, end: bool| {
                let (top, low) = (h * up(a.max(b)), h * up(a.min(b)));
                let r = if end { 4f32.min(wide / 2.0).min(low - top) } else { 0.0 };
                let up = b >= a;
                out.rounded_rect_corners([x, top, wide, low - top], if up { [r, r, 0.0, 0.0] } else { [0.0, 0.0, r, r] }, c)
            };
            match mark {
                Mark::Bar => {
                    let k = values.len().max(1) as f32;
                    let one = ((slot * 0.72 - 2.0 * (k - 1.0)) / k).clamp(1.0, 24.0);
                    let all = one * k + 2.0 * (k - 1.0);
                    for (s, v) in values.iter().enumerate() {
                        for (i, v) in v.iter().enumerate() {
                            if let Some(v) = v { out = bar(out, x(i) - all / 2.0 + s as f32 * (one + 2.0), one, base, *v, tints[s], true) }
                        }
                    }
                }
                Mark::Stacked => {
                    let one = (slot * 0.72).clamp(1.0, 24.0);
                    for i in 0..n {
                        let (mut above, mut below) = (0.0, 0.0);
                        let last = |sign: f64| values.iter().rposition(|v| v[i].is_some_and(|v| v * sign > 0.0));
                        let ends = [last(1.0), last(-1.0)];
                        for (s, v) in values.iter().enumerate() {
                            let Some(v) = v[i].filter(|v| *v != 0.0) else { continue };
                            let from = if v > 0.0 { &mut above } else { &mut below };
                            out = bar(out, x(i) - one / 2.0, one, *from, *from + v, tints[s], ends.contains(&Some(s)));
                            *from += v;
                            // White between the parts, where it isn't the end.
                            if !ends.contains(&Some(s)) { out = out.rect([x(i) - one / 2.0, h * up(*from) - 1.0, one, 2.0], paper) }
                        }
                    }
                }
                _ => for (s, v) in values.iter().enumerate() {
                    // A day without a number is a hole, and not a zero.
                    let mut runs: Vec<Vec<[f32; 2]>> = vec![Vec::new()];
                    for (i, v) in v.iter().enumerate() {
                        match v {
                            Some(v) => runs.last_mut().into_iter().for_each(|r| r.push([x(i), h * up(*v)])),
                            None => runs.push(Vec::new()),
                        }
                    }
                    let last = runs.iter().rev().find_map(|r| r.last().copied());
                    for r in runs.into_iter().filter(|r| !r.is_empty()) {
                        if mark == Mark::Area && r.len() > 1 {
                            let mut under = r.clone();
                            under.extend([[r[r.len() - 1][0], h * up(base)], [r[0][0], h * up(base)]]);
                            out = out.fill(under, tints[s].alpha(0.12));
                        }
                        if r.len() > 1 { out = out.stroke(r, 2.0, tints[s]) } else { out = out.rounded_rect([r[0][0] - 2.5, r[0][1] - 2.5, 5.0, 5.0], 2.5, tints[s]) }
                    }
                    if let Some([a, b]) = last { out = out.rounded_rect([a - 6.0, b - 6.0, 12.0, 12.0], 6.0, paper).rounded_rect([a - 4.0, b - 4.0, 8.0, 8.0], 4.0, tints[s]) }
                },
            }
            if let Some(v) = target {
                let y = h * up(v);
                out = out.stroke_styled(vec![[0.0, y], [w, y]], false, 1.5, StrokeStyle::new().with_cap(LineCap::Butt).with_dash_array([6.0, 4.0]), soft);
            }
            out
        };
        // Bands over it that answer to the pointer. So many that each is wide enough to be hit.
        let each = (n as f32 * 6.0 / plot).ceil().max(1.0) as usize;
        let bands = row().absolute(0.0, 0.0).w_full().h(high).children((0..n).step_by(each).map(|i| el().grow(each.min(n - i) as f32).min_w(0.0).h_full().hover_fill(t.wash).help(self.tip(i + (each.min(n - i) - 1) / 2))));
        let far = self.labels.iter().map(|s| wide(s)).fold(0.0, f32::max).min(110.0) + 14.0;
        let mut every = (far / slot.max(0.01)).ceil().max(1.0) as usize;
        let place = |i: usize| {
            // As wide as its own words, so that the last one stays under its bar.
            let own = (wide(self.name(i)) + 6.0).min(far);
            ((left + slot * (i as f32 + 0.5) - own / 2.0).clamp(0.0, (w - own).max(0.0)), own)
        };
        // At the edge it moves in a little, and then the one before it needs more room too.
        while n > every && place(n - 1).0 < place(n - 1 - every).0 + place(n - 1 - every).1 + 6.0 { every += 1 }
        // The last one always has its name, because it is the one that is read first.
        let first = if n > 0 { (n - 1) % every } else { 0 };
        let below = el().w_full().h(AXIS).children((first..n).step_by(every).map(|i| {
            let (x, own) = place(i);
            row().absolute(x, 4.0).w(own).justify_center().child(small(t, self.name(i).to_owned()).truncate())
        }));
        col().w_full().children(self.legend(t))
            .child(row().w_full().child(axis).child(el().grow(1.0).min_w(0.0).h(high).child(el().absolute(0.0, 0.0).w_full().h(high).shape_with(marks)).child(bands)))
            .child(below)
            .children(target.map(|v| small(t, format!("Goal {}", self.format.write(v))).pt(4.0)))
    }

    /// One row for each name, with its number.
    fn lying(&self, t: Theme, w: f32) -> El {
        let n = self.len();
        let most = (0..n).filter_map(|i| self.at(0, i)).fold(0.0, f64::max);
        let first = self.at(0, 0).unwrap_or(0.0);
        let c = self.series.first().map_or(Tint::Series(0), |s| s.tint).color(t);
        let name_w = self.labels.iter().map(|s| wide(s)).fold(0.0, f32::max).clamp(40.0, (w * 0.36).max(60.0)) + 4.0;
        let words = |i: usize| {
            let v = self.at(0, i).unwrap_or(0.0);
            // What part of the first step is left says more than the number alone.
            if self.mark == Mark::Funnel && i > 0 && first > 0.0 { format!("{}  \u{b7}  {}", self.format.short(v), Format::Percent.write(v / first)) } else { self.format.short(v) }
        };
        let end_w = (0..n).map(|i| wide(&words(i))).fold(0.0, f32::max) + 6.0;
        col().w_full().gap(4.0).children((0..n).map(|i| {
            let k = if most > 0.0 { (self.at(0, i).unwrap_or(0.0) / most).clamp(0.0, 1.0) as f32 } else { 0.0 };
            row().w_full().h(26.0).gap(10.0).items_center().radius(6.0).hover_fill(t.wash).help(self.tip(i))
                .child(text(self.name(i).to_owned()).font(theme::UI_SMALL).color(t.ink).w(name_w).truncate())
                .child(el().grow(1.0).min_w(20.0).h(16.0).shape_with(move |[w, h], _| if k <= 0.0 { Lines::new().rect([0.0, 0.0, 1.5, h], c) } else { Lines::new().rounded_rect_corners([0.0, 0.0, (w * k).max(3.0), h], [0.0, 4.0, 4.0, 0.0], c) }))
                .child(row().w(end_w).justify_end().child(small(t, words(i))))
        }))
    }

    /// A ring, with every part and what share it has beside it.
    fn pie(&self, t: Theme, w: f32) -> El {
        let n = self.len().min(MOST_SERIES);
        let v: Vec<f64> = (0..n).map(|i| self.at(0, i).unwrap_or(0.0).max(0.0)).collect();
        let sum: f64 = v.iter().sum();
        let size = self.high.min(w * 0.44).max(90.0);
        let parts = v.clone();
        let tint = move |i: usize| Tint::Series(i as u8);
        let ring = el().size(size, size).shape_with(move |[w, _], _| {
            let (r, thick) = (w / 2.0, (w * 0.17).max(12.0));
            let mut out = Lines::new();
            let mut at = 0.0f32;
            for (i, v) in parts.iter().enumerate() {
                let k = if sum > 0.0 { (v / sum) as f32 } else { 0.0 };
                // Two points of white between them, unless there is only one.
                let gap = if k > 0.995 { 0.0 } else { 1.0 / (r - thick / 2.0) };
                let turn = std::f32::consts::TAU;
                let (a, b) = (at * turn - turn / 4.0 + gap, (at + k) * turn - turn / 4.0 - gap);
                if b > a { out = out.fill(ring(r, r, r - thick, a, b), tint(i).color(t)) }
                at += k;
            }
            out
        });
        let whole = col().absolute(0.0, 0.0).w(size).h(size).center().child(text(self.format.short(sum)).font(theme::UI_PART).color(t.ink)).child(small(t, "in all"));
        let names = col().grow(1.0).min_w(0.0).gap(1.0).children((0..n).map(|i| {
            let k = if sum > 0.0 { v[i] / sum } else { 0.0 };
            row().w_full().h(26.0).px(6.0).gap(9.0).items_center().radius(6.0).hover_fill(t.wash).help(self.tip(i)).child(swatch(t, tint(i)))
                .child(text(self.name(i).to_owned()).font(theme::UI_SMALL).color(t.ink).grow(1.0).min_w(0.0).truncate())
                .child(small(t, self.format.short(v[i]))).child(row().w(44.0).justify_end().child(small(t, Format::Percent.write((k * 100.0).round() / 100.0))))
        }));
        if w < 300.0 {
            return col().w_full().gap(12.0).items_center().child(el().size(size, size).child(ring).child(whole)).child(names.w_full());
        }
        row().w_full().gap(20.0).items_center().child(el().size(size, size).child(ring).child(whole)).child(names)
    }

    fn heat(&self, t: Theme, w: f32) -> El {
        let n = self.len();
        let most = (0..self.series.len()).flat_map(|s| (0..n).filter_map(move |i| self.at(s, i))).fold(0.0, f64::max);
        let name_w = self.series.iter().map(|s| wide(&s.name)).fold(0.0, f32::max).clamp(0.0, 120.0) + 8.0;
        let cell = ((w - name_w) / n.max(1) as f32 - 2.0).max(3.0);
        let far = self.labels.iter().map(|s| wide(s)).fold(0.0, f32::max) + 8.0;
        let every = (far / (cell + 2.0)).ceil().max(1.0) as usize;
        col().w_full().gap(2.0).children(self.series.iter().enumerate().map(|(s, x)| {
            row().w_full().h(22.0).gap(2.0).items_center().child(small(t, x.name.clone()).w(name_w - 2.0).truncate()).children((0..n).map(|i| {
                let v = self.at(s, i);
                let c = v.filter(|_| most > 0.0).map_or(t.wash, |v| if v <= 0.0 { t.wash } else { Tint::Ramp((v / most) as f32).color(t) });
                el().grow(1.0).min_w(0.0).h(20.0).radius(3.0).fill(c).help(format!("{}, {}\n{}", x.name, self.name(i), v.map_or_else(|| "Nothing".into(), |v| self.format.write(v))))
            }))
        })).child(el().w_full().h(AXIS).children((0..n).step_by(every).map(|i| el().absolute(name_w + (cell + 2.0) * i as f32, 2.0).child(small(t, self.name(i).to_owned())))))
    }
}

/// Points along a circle, close enough together to look round.
pub fn arc(c: f32, r: f32, a: f32, b: f32) -> Vec<[f32; 2]> {
    let n = (((b - a).abs() * r / 3.0).ceil() as usize).clamp(2, 240);
    (0..=n).map(|i| a + (b - a) * i as f32 / n as f32).map(|x| [c + r * x.cos(), c + r * x.sin()]).collect()
}

/// A part of a ring as a shape.
pub fn ring(c: f32, out: f32, within: f32, a: f32, b: f32) -> Vec<[f32; 2]> {
    let mut all = arc(c, out, a, b);
    all.extend(arc(c, within, a, b).into_iter().rev());
    all
}

impl Table {
    pub fn words(&self) -> String {
        let line = |r: &[String]| r.join(", ");
        let heads: Vec<String> = self.heads.iter().map(|h| h.0.clone()).collect();
        std::iter::once(line(&heads)).chain(self.rows.iter().take(20).map(|r| line(r))).collect::<Vec<_>>().join("\n")
    }

    pub fn tall(&self) -> f32 {
        29.0 + self.rows.len() as f32 * 31.0 + if self.more > 0 { 26.0 } else { 0.0 }
    }

    pub fn view(&self, t: Theme, w: f32) -> El {
        // As wide as what is in them, so that numbers stay beside their names.
        let need: Vec<f32> = self.heads.iter().enumerate().map(|(i, h)| self.rows.iter().take(40).filter_map(|r| r.get(i)).map(|s| wide(s)).fold(wide(&h.0), f32::max).clamp(36.0, 280.0) + 22.0).collect();
        let mut need = need;
        // Names give way before somebody has to push the table around.
        let over = need.iter().sum::<f32>() - w;
        if over > 0.0 {
            let can: Vec<f32> = need.iter().zip(&self.heads).map(|(n, h)| if h.1 { 0.0 } else { (n - 104.0).max(0.0) }).collect();
            let all: f32 = can.iter().sum();
            if all > 0.0 { need.iter_mut().zip(can).for_each(|(n, c)| *n -= c * (over / all).min(1.0)) }
        }
        let sum: f32 = need.iter().sum::<f32>().floor();
        let cell = |i: usize, s: String, head: bool| {
            let right = self.heads[i].1;
            let words = text(s).font(if head { theme::UI_LABEL } else { theme::UI_SMALL }).color(if head { t.soft } else { t.ink }).truncate();
            let c = row().h(if head { 28.0 } else { 30.0 }).pr(if right { 0.0 } else { 12.0 }).pl(if right { 12.0 } else { 0.0 }).items_center().child(words.shrink());
            let c = if right { c.justify_end() } else { c };
            if sum > w { c.w(need[i]) } else { c.grow(need[i]).min_w(0.0) }
        };
        let body = col().w(sum.max(w)).role("table")
            .child(row().w_full().border_sides([0.0, 0.0, 1.0, 0.0], t.line).role("row").children(self.heads.iter().enumerate().map(|(i, h)| cell(i, h.0.clone(), true).role("columnheader"))))
            .children(self.rows.iter().enumerate().map(|(n, r)| {
                let line = if n + 1 < self.rows.len() { t.hair } else { Color::TRANSPARENT };
                row().w_full().border_sides([0.0, 0.0, 1.0, 0.0], line).role("row").hover_fill(t.wash).children((0..self.heads.len()).map(|i| cell(i, r.get(i).cloned().unwrap_or_default(), false).role("cell")))
            }));
        let body = if sum > w { el().w_full().scroll_x().child(body) } else { body };
        col().w_full().child(body).children((self.more > 0).then(|| small(t, format!("And {} more", Format::Plain.write(self.more as f64))).pt(8.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart(mark: Mark, v: &[&[f64]]) -> Chart {
        Chart { labels: (0..v[0].len()).map(|i| format!("d{i}")).collect(), series: v.iter().enumerate().map(|(i, v)| Series { name: format!("s{i}"), values: v.iter().map(|v| Some(*v)).collect(), tint: Tint::Series(i as u8) }).collect(), ..Chart::new(mark) }
    }

    #[test]
    fn numbers_as_large_as_there_are_can_be_drawn() {
        let m = f64::MAX;
        for mark in [Mark::Line, Mark::Area, Mark::Bar, Mark::Stacked, Mark::Rank, Mark::Pie, Mark::Funnel, Mark::Heat, Mark::Spark, Mark::Meter] {
            for v in [&[-1e308, 1e308][..], &[m, m], &[-m, m, 0.0], &[-m, -m], &[1e300, 1.000_000_1e300], &[5e-324, 0.0], &[1e17, 1e17 + 16.0], &[f64::INFINITY, 1.0]] {
                for high in [40.0, 180.0] {
                    let mut c = chart(mark, &[v, v]);
                    (c.high, c.target) = (high, Some(m));
                    let t = crate::sample::app().theme();
                    drop(c.view(t, 300.0));
                    c.target = None;
                    drop(c.view(t, 300.0));
                    let (lo, hi) = c.span();
                    let steps = ticks(lo, hi, 4);
                    assert!(steps.iter().all(|x| !x.is_nan()) && !steps.is_empty(), "{v:?} {steps:?}");
                }
            }
        }
    }

    #[test]
    fn a_chart_never_lies_about_size() {
        assert_eq!(chart(Mark::Bar, &[&[90.0, 100.0]]).span(), (0.0, 100.0));
        assert_eq!(chart(Mark::Line, &[&[-5.0, -2.0]]).span(), (-5.0, 0.0));
        assert_eq!(chart(Mark::Stacked, &[&[1.0, 2.0], &[3.0, -4.0]]).span(), (-4.0, 4.0));
        assert_eq!(chart(Mark::Line, &[&[1.06, 1.07]]).span(), (1.06, 1.07));
        assert_eq!(chart(Mark::Area, &[&[1.06, 1.07]]).span(), (0.0, 1.07));
        assert_eq!(chart(Mark::Bar, &[&[0.0]]).span(), (0.0, 1.0));
        assert_eq!(chart(Mark::Bar, &[&[f64::NAN]]).span(), (0.0, 1.0));
        assert_eq!(chart(Mark::Spark, &[&[90.0, 100.0]]).span(), (90.0, 100.0));
    }

    #[test]
    fn a_chart_is_words_and_a_table_too() {
        let c = chart(Mark::Bar, &[&[1.0, 2000.0], &[3.0, 4.0]]);
        assert_eq!(c.words(), "s0, s1: d0 s0  1 s1  3, d1 s0  2,000 s1  4");
        assert_eq!(c.table().rows, [["d0", "1", "3"], ["d1", "2,000", "4"]]);
    }
}
