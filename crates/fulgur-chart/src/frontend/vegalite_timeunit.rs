//! Vega-Lite `encoding.<channel>.timeUnit`.
//!
//! Vega-Lite derives a new field for every `(field, timeUnit)` pair: each timestamp is
//! truncated to the requested parts and the remaining parts are filled from the base
//! date 2012-01-01 (a Sunday, so `day` maps weekdays onto 2012-01-01..07). The channel
//! then encodes the derived field. This module does the same as a rewrite of the spec
//! before mark parsing:
//!
//! - every data object's `values` records gain the derived field, named the way
//!   Vega-Lite titles it (`"date (year-month)"`), so the default axis title matches;
//! - a temporal channel encodes the truncated timestamp (an RFC 3339 string);
//! - a nominal / ordinal channel encodes the time unit's label (`"Jan"`, `"2012 Q1"`)
//!   and, when the channel has no `sort`, gets an explicit chronological sort.
//!
//! Every timestamp is read and written in UTC, so `utc`-prefixed units behave the same
//! as local ones.

use crate::temporal::{bounded_error_fragment, vega_millis};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, Weekday};

/// Vega-Lite's base year for parts a time unit leaves out.
const BASE_YEAR: i32 = 2012;

/// Channels whose discrete domain order follows `encoding.<channel>.sort`.
const SORTABLE_CHANNELS: &[&str] = &["x", "y", "color", "xOffset", "yOffset", "theta"];

/// Marks whose discrete channels do not honour `encoding.<channel>.sort`.
const UNSORTED_MARKS: &[&str] = &["image"];

/// Vega-Lite's single and multi time units (without `utc`), minus the `week` ones.
/// Other part combinations, such as `monthday`, are not Vega-Lite time units.
const VEGA_LITE_UNITS: &[&str] = &[
    "year",
    "quarter",
    "month",
    "day",
    "dayofyear",
    "date",
    "hours",
    "minutes",
    "seconds",
    "milliseconds",
    "yearquarter",
    "yearquartermonth",
    "yearmonth",
    "yearmonthdate",
    "yearmonthdatehours",
    "yearmonthdatehoursminutes",
    "yearmonthdatehoursminutesseconds",
    "yeardayofyear",
    "quartermonth",
    "monthdate",
    "monthdatehours",
    "monthdatehoursminutes",
    "monthdatehoursminutesseconds",
    "dayhours",
    "dayhoursminutes",
    "dayhoursminutesseconds",
    "hoursminutes",
    "hoursminutesseconds",
    "minutesseconds",
    "secondsmilliseconds",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Part {
    Year,
    Quarter,
    Month,
    DayOfYear,
    Date,
    Day,
    Hours,
    Minutes,
    Seconds,
    Milliseconds,
}

impl Part {
    /// Longest names first so `dayofyear` is not read as `day`.
    const NAMES: [(&'static str, Part); 10] = [
        ("year", Part::Year),
        ("quarter", Part::Quarter),
        ("month", Part::Month),
        ("dayofyear", Part::DayOfYear),
        ("date", Part::Date),
        ("day", Part::Day),
        ("hours", Part::Hours),
        ("minutes", Part::Minutes),
        ("seconds", Part::Seconds),
        ("milliseconds", Part::Milliseconds),
    ];

    fn title(self) -> &'static str {
        match self {
            Part::Year => "year",
            Part::Quarter => "quarter",
            Part::Month => "month",
            Part::DayOfYear => "dayofyear",
            Part::Date => "date",
            Part::Day => "day",
            Part::Hours => "hours",
            Part::Minutes => "minutes",
            Part::Seconds => "seconds",
            Part::Milliseconds => "milliseconds",
        }
    }
}

/// The time unit as Vega-Lite's default titles name it, such as `year-month`. `None` for
/// units that are not supported.
pub(super) fn unit_title(raw: &str) -> Option<String> {
    TimeUnit::parse(raw, "").ok().map(|unit| unit.title())
}

/// A parsed time unit: its parts in canonical order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct TimeUnit(Vec<Part>);

impl TimeUnit {
    pub(super) fn parse(raw: &str, path: &str) -> Result<Self, String> {
        let invalid = || {
            format!(
                "{path}.timeUnit {:?} is not a supported time unit",
                bounded_error_fragment(raw)
            )
        };
        let mut rest = raw.strip_prefix("utc").unwrap_or(raw);
        // Only the units Vega-Lite defines; `week` units are not supported yet.
        if !VEGA_LITE_UNITS.contains(&rest) {
            return Err(invalid());
        }
        let mut parts = Vec::new();
        while !rest.is_empty() {
            let (name, part) = Part::NAMES
                .iter()
                .find(|(name, _)| rest.starts_with(name))
                .ok_or_else(invalid)?;
            // Parts must appear in canonical order, each at most once.
            if parts.last().is_some_and(|last| last >= part) {
                return Err(invalid());
            }
            parts.push(*part);
            rest = &rest[name.len()..];
        }
        if parts.is_empty() {
            return Err(invalid());
        }
        Ok(Self(parts))
    }

    fn has(&self, part: Part) -> bool {
        self.0.contains(&part)
    }

    pub(super) fn is_quarter(&self) -> bool {
        self.0 == [Part::Quarter]
    }

    /// Vega-Lite's default title suffix: `year-month-date`.
    pub(super) fn title(&self) -> String {
        self.0
            .iter()
            .map(|part| part.title())
            .collect::<Vec<_>>()
            .join("-")
    }

    /// Truncate `timestamp` to this unit, filling the parts it leaves out from
    /// 2012-01-01T00:00:00.000.
    pub(super) fn truncate(&self, timestamp: OffsetDateTime) -> Option<PrimitiveDateTime> {
        let year = if self.has(Part::Year) {
            timestamp.year()
        } else {
            BASE_YEAR
        };
        let date = if self.has(Part::DayOfYear) {
            Date::from_ordinal_date(year, timestamp.ordinal()).ok()?
        } else if self.has(Part::Day) && !self.has(Part::Date) {
            // 2012-01-01 is a Sunday, so day N of the week lands on January N + 1.
            let day = timestamp.weekday().number_days_from_sunday() + 1;
            Date::from_calendar_date(year, Month::January, day).ok()?
        } else {
            let month = if self.has(Part::Month) {
                timestamp.month()
            } else if self.has(Part::Quarter) {
                let quarter_start = (u8::from(timestamp.month()) - 1) / 3 * 3 + 1;
                Month::try_from(quarter_start).ok()?
            } else {
                Month::January
            };
            let day = if self.has(Part::Date) {
                timestamp.day()
            } else {
                1
            };
            Date::from_calendar_date(year, month, day).ok()?
        };
        let pick = |part: Part, value: u8| if self.has(part) { value } else { 0 };
        let time = Time::from_hms_milli(
            pick(Part::Hours, timestamp.hour()),
            pick(Part::Minutes, timestamp.minute()),
            pick(Part::Seconds, timestamp.second()),
            if self.has(Part::Milliseconds) {
                timestamp.millisecond()
            } else {
                0
            },
        )
        .ok()?;
        Some(PrimitiveDateTime::new(date, time))
    }

    /// Turn the names of days or months in a `sort` into the labels of this unit.
    fn write_labels(&self, order: &mut [Value]) {
        let title = self.title();
        for value in order {
            let Some(name) = value.as_str() else {
                continue;
            };
            let label = match title.as_str() {
                "day" => WEEKDAYS
                    .into_iter()
                    .find(|day| names_label(name, &day.to_string()))
                    .map(weekday_abbreviation),
                "month" => (1..=12)
                    .filter_map(|month| Month::try_from(month).ok())
                    .find(|month| names_label(name, &month.to_string()))
                    .map(month_abbreviation),
                _ => None,
            };
            if let Some(label) = label {
                *value = Value::from(label);
            }
        }
    }

    /// Turn the values of a discrete `domain`, such as the number of a month, into the labels
    /// of this unit.
    fn write_domain_labels(&self, domain: &mut [Value]) {
        let title = self.title();
        for value in domain {
            let label = super::transform::temporal_value(value, &title)
                .ok()
                .and_then(|millis| {
                    OffsetDateTime::from_unix_timestamp_nanos(millis as i128 * 1_000_000).ok()
                })
                .and_then(|date| Some(self.label(self.truncate(date)?)));
            if let Some(label) = label {
                *value = label.into();
            }
        }
    }

    /// Write the end of the unit that `field` holds into the `end` of each record. A
    /// `shifted` start moves the unit back by a share of its length, with a start of its own.
    pub(super) fn write_ends(
        &self,
        records: &mut [Value],
        field: &str,
        end: &str,
        shifted: Option<(&str, f64)>,
    ) -> Result<(), String> {
        let text = |date: Option<PrimitiveDateTime>| {
            date.map_or(Value::Null, |date| Value::String(rfc3339(date)))
        };
        // Few units hold most records.
        let mut known: Option<(Value, Value, Value)> = None;
        for record in records.iter_mut().filter_map(Value::as_object_mut) {
            let own = record.get(field);
            if let Some((_, first, last)) = known.as_ref().filter(|known| own == Some(&known.0)) {
                if let Some((name, _)) = shifted {
                    record.insert(name.to_owned(), first.clone());
                }
                record.insert(end.to_owned(), last.clone());
                continue;
            }
            let own = own.cloned();
            let start = read_timestamp(record, field)?
                .map(|start| PrimitiveDateTime::new(start.date(), start.time()));
            let next = start.and_then(|start| self.end(start));
            let back = |from: Option<PrimitiveDateTime>, to: Option<PrimitiveDateTime>, share| {
                let (from, to) = (from?, to?);
                to.checked_sub((to - from) * share)
            };
            let (first, last) = match shifted {
                Some((name, share)) => {
                    let previous = start.and_then(|start| self.neighbor(start, -1));
                    let first = text(back(previous, start, share));
                    record.insert(name.to_owned(), first.clone());
                    (first, text(back(start, next, share)))
                }
                None => (Value::Null, text(next)),
            };
            record.insert(end.to_owned(), last.clone());
            known = own.map(|own| (own, first, last));
        }
        Ok(())
    }

    /// The start of the next unit after a truncated timestamp.
    pub(super) fn end(&self, start: PrimitiveDateTime) -> Option<PrimitiveDateTime> {
        self.neighbor(start, 1)
    }

    /// The start of the unit `count` units after a truncated timestamp.
    fn neighbor(&self, start: PrimitiveDateTime, count: i32) -> Option<PrimitiveDateTime> {
        let months = match self.0.last()? {
            Part::Year => 12,
            Part::Quarter => 3,
            Part::Month => 1,
            Part::Date | Part::Day | Part::DayOfYear => {
                return start.checked_add(time::Duration::DAY * count);
            }
            Part::Hours => return start.checked_add(time::Duration::HOUR * count),
            Part::Minutes => return start.checked_add(time::Duration::MINUTE * count),
            Part::Seconds => return start.checked_add(time::Duration::SECOND * count),
            Part::Milliseconds => {
                return start.checked_add(time::Duration::MILLISECOND * count);
            }
        };
        // These units start on the first of a month.
        let month = i32::from(u8::from(start.month())) - 1 + months * count;
        let next = Month::try_from((month.rem_euclid(12) + 1) as u8).ok()?;
        let year = start.year() + month.div_euclid(12);
        let date = Date::from_calendar_date(year, next, start.day()).ok()?;
        Some(PrimitiveDateTime::new(date, start.time()))
    }

    /// The d3 format of Vega-Lite's labels (`timeUnitSpecifier` of Vega).
    pub(super) fn specifier(&self) -> String {
        let mut rest = self.0.as_slice();
        let mut specifier = String::new();
        while let [first, others @ ..] = rest {
            let (text, used) = match (first, others) {
                (Part::Year, [Part::Month, Part::Date, ..]) => ("%b %d, %Y ", 3),
                (Part::Year, [Part::Month, ..]) => ("%b %Y ", 2),
                (Part::Year, _) => ("%Y ", 1),
                (Part::Quarter, _) => ("Q%q ", 1),
                (Part::Month, _) => ("%b ", 1),
                (Part::DayOfYear, _) => ("%j ", 1),
                (Part::Date, _) => ("%d ", 1),
                (Part::Day, _) => ("%a ", 1),
                (Part::Hours, [Part::Minutes, ..]) => ("%H:%M", 2),
                (Part::Hours, _) => ("%H:00", 1),
                (Part::Minutes, _) => ("00:%M", 1),
                (Part::Seconds, _) => (":%S", 1),
                (Part::Milliseconds, _) => (".%L", 1),
            };
            specifier.push_str(text);
            rest = &rest[used..];
        }
        specifier.truncate(specifier.trim_end().len());
        specifier
    }

    /// How long the smallest part lasts at least, as Vega-Lite measures it from January
    /// 2001. Days of the week have no length.
    pub(super) fn length(&self) -> Option<f64> {
        const DAY: f64 = 86_400_000.0;
        Some(match self.0.last()? {
            Part::Year => 365.0 * DAY,
            Part::Quarter => 90.0 * DAY,
            Part::Month => 31.0 * DAY,
            Part::DayOfYear | Part::Date => DAY,
            Part::Day => return None,
            Part::Hours => 3_600_000.0,
            Part::Minutes => 60_000.0,
            Part::Seconds => 1_000.0,
            Part::Milliseconds => 1.0,
        })
    }

    /// Whether Vega-Lite leaves the number of ticks to Vega, whatever the size of the view.
    pub(super) fn has_ten_ticks(&self) -> bool {
        matches!(
            self.0[..],
            [Part::Month | Part::Hours | Part::Day | Part::Quarter]
        )
    }

    /// Whether a legend of its colors has symbols and no color bar.
    pub(super) fn has_symbol_legend(&self) -> bool {
        matches!(self.0[..], [Part::Month | Part::Day | Part::Quarter])
    }

    /// Discrete label of a truncated timestamp in Vega-Lite's default format.
    fn label(&self, value: PrimitiveDateTime) -> String {
        let millis = (value.assume_utc().unix_timestamp_nanos() / 1_000_000) as i64;
        crate::d3time::TimeFormat::parse(&self.specifier())
            .ok()
            .and_then(|format| format.format(millis))
            .unwrap_or_default()
    }
}

/// Whether `name` spells `label` in full or by its first three letters, in any case.
fn names_label(name: &str, full: &str) -> bool {
    name.eq_ignore_ascii_case(full)
        || full
            .get(..3)
            .is_some_and(|label| name.eq_ignore_ascii_case(label))
}

const WEEKDAYS: [Weekday; 7] = [
    Weekday::Monday,
    Weekday::Tuesday,
    Weekday::Wednesday,
    Weekday::Thursday,
    Weekday::Friday,
    Weekday::Saturday,
    Weekday::Sunday,
];

fn weekday_abbreviation(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Monday => "Mon",
        Weekday::Tuesday => "Tue",
        Weekday::Wednesday => "Wed",
        Weekday::Thursday => "Thu",
        Weekday::Friday => "Fri",
        Weekday::Saturday => "Sat",
        Weekday::Sunday => "Sun",
    }
}

fn month_abbreviation(month: Month) -> &'static str {
    match month {
        Month::January => "Jan",
        Month::February => "Feb",
        Month::March => "Mar",
        Month::April => "Apr",
        Month::May => "May",
        Month::June => "Jun",
        Month::July => "Jul",
        Month::August => "Aug",
        Month::September => "Sep",
        Month::October => "Oct",
        Month::November => "Nov",
        Month::December => "Dec",
    }
}

pub(super) fn rfc3339(value: PrimitiveDateTime) -> String {
    let year = match value.year() {
        year @ 0..=9999 => format!("{year:04}"),
        // ECMAScript's expanded years.
        year => format!("{year:+07}"),
    };
    format!(
        "{year}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        u8::from(value.month()),
        value.day(),
        value.hour(),
        value.minute(),
        value.second(),
        value.millisecond()
    )
}

/// How a derived value is written, after the channel's `type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Encoded {
    /// `temporal`: an RFC 3339 timestamp.
    Timestamp,
    /// `nominal` / `ordinal`: a label such as `Jan`.
    Label,
    /// `quantitative`: epoch milliseconds, the number Vega-Lite reads a date as.
    Millis,
}

/// One derived field: `field` truncated to `unit`, encoded after the channel type.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Derivation {
    field: String,
    unit: TimeUnit,
    encoded: Encoded,
}

impl Derivation {
    fn name(&self) -> String {
        format!("{} ({})", self.field, self.unit.title())
    }
}

/// Marks a channel that reads a column of time units. Holds the field of the dates.
pub(super) const SOURCE_KEY: &str = "\u{0}timeUnitOf";

/// The field of the dates behind a channel of time units, and the title of the unit.
pub(super) fn source(channel: &Value) -> Option<(&str, &str)> {
    let source = channel.get(SOURCE_KEY)?.as_str()?;
    // Another view may have replaced the field of the channel.
    let title = channel.get("field")?.as_str()?.strip_prefix(source)?;
    Some((source, title.strip_prefix(" (")?.strip_suffix(')')?))
}

/// A `timeUnit` channel found in the spec, rewritten once its tables are known.
struct PendingTimeUnit {
    /// Path of object keys from the spec root down to the view that owns the channel.
    view: Vec<String>,
    channel: String,
    derivation: Derivation,
    /// A discrete channel without `sort`, or with only a direction, gets an explicit
    /// chronological order: `Some(descending)`.
    chronological: Option<bool>,
    /// Set when only some of the layers drawing a shared channel honour `sort`: those
    /// layers get their own copy of the channel with the order, the rest keep data order.
    sorted_leaves: Vec<Vec<String>>,
    /// Set when no layer drawing the channel honours `sort`: a bare direction is then
    /// dropped so those marks keep data order instead of rejecting the key.
    drop_sort: bool,
}

/// What later steps need to know about a spec's time units, which are plain fields by then.
#[derive(Clone, Debug, Default)]
pub(in crate::frontend) struct ColorTimeKeys {
    /// The derived `color` fields. Vega-Lite stacks by the derived dates, not by the labels
    /// (or the color sort), so the stack order reads them here.
    pub(in crate::frontend) colors: Vec<ColorTimeKey>,
    /// The dates (Unix milliseconds) behind the labels of each discrete time unit, over
    /// every table that derives it, by the unit's title (`year-month`).
    chronologies: HashMap<String, HashMap<String, i64>>,
    /// The discrete time-unit channels of each unit view, by composition path and channel.
    channels: HashMap<(String, String), DatedChannel>,
    /// The composition paths of the unit views with any time unit.
    views: HashSet<String>,
    /// The derived `x` fields, whose axis labels stay horizontal.
    x_fields: HashSet<String>,
    /// The nodes whose views were split up into facets later.
    pub(in crate::frontend) facets: super::facet::Facets,
    /// The defaults of the position axes, which have nothing to do with time units but go
    /// to the same places.
    pub(in crate::frontend) axes: super::axis_config::AxisConfig,
    /// The defaults of the position scales, likewise.
    pub(in crate::frontend) scales: super::scale_config::ScaleConfig,
    /// The look of the views, likewise.
    pub(in crate::frontend) view_config: super::view_box::ViewConfig,
    /// What tells the records of the views apart for scales of quantiles, likewise.
    pub(super) quantile_sources: super::quantile_sources::QuantileSources,
    /// How the default titles name the fields, likewise.
    pub(in crate::frontend) titles: super::field_titles::FieldTitles,
    /// The field each derived one comes from, and what Vega-Lite calls the derived one.
    sources: HashMap<String, (String, String)>,
    /// The time unit of each derived field.
    units: HashMap<String, TimeUnit>,
    /// The derived field that each field with shifted starts comes from.
    shifted: HashMap<String, String>,
    /// What the categories of all position channels stand for that are no strings in the
    /// data, by label. Views that share a scale show each other's.
    pub(super) categories: super::axis::CategoryValues,
    /// The field that orders the slices of one color in a stack that places labels: Vega-Lite
    /// stacks texts by color and then by what they write, but arcs by color alone.
    pub(super) arc_labels: Option<String>,
    /// The budget for the tests of the conditions and the label expressions of the whole spec.
    pub(super) test_meter: Rc<super::expr::Meter>,
}

/// A channel whose labels stand for dates.
#[derive(Clone, Debug)]
struct DatedChannel {
    unit: String,
    /// `Some(descending)` when the channel sorts by its dates.
    direction: Option<bool>,
}

impl ColorTimeKeys {
    /// Whether the view at `leaf` has a time unit on any channel.
    pub(in crate::frontend) fn has_time_unit(&self, leaf: &str) -> bool {
        self.views.contains(&*self.facets.undivided(leaf))
    }

    /// The time unit that the derived `field` holds.
    pub(super) fn unit(&self, field: &str) -> Option<&TimeUnit> {
        self.units.get(field)
    }

    /// The dates (Unix milliseconds) behind the labels of `unit`.
    pub(super) fn label_dates(&self, unit: &TimeUnit) -> Option<&HashMap<String, i64>> {
        self.chronologies.get(&unit.title())
    }

    /// The field that the derived `field` comes from, and Vega-Lite's name of the latter.
    pub(super) fn source(&self, field: &str) -> Option<(&str, &str)> {
        let (source, name) = self.sources.get(field)?;
        Some((source, name))
    }

    /// Let `name` stand for the derived `field`, whose units it holds with other starts.
    pub(super) fn add_shifted(&mut self, field: &str, name: &str) {
        if let Some(source) = self.sources.get(field).cloned() {
            self.sources.insert(name.to_owned(), source);
        }
        if let Some(unit) = self.units.get(field).cloned() {
            self.units.insert(name.to_owned(), unit);
        }
        if self.x_fields.contains(field) {
            self.x_fields.insert(name.to_owned());
        }
        self.shifted.insert(name.to_owned(), field.to_owned());
    }

    /// The field whose units `field` holds with other starts, or `field` itself.
    pub(super) fn unshifted<'a>(&'a self, field: &'a str) -> &'a str {
        self.shifted.get(field).map_or(field, String::as_str)
    }

    /// The labels that the time-unit `channel` of the view at `leaf` may show, with their
    /// dates, and `Some(descending)` if it sorts by them. `None` for a channel that
    /// shows a field of the data.
    pub(in crate::frontend) fn chronology(
        &self,
        leaf: &str,
        channel: &str,
    ) -> Option<(&HashMap<String, i64>, Option<bool>)> {
        let dated = self
            .channels
            .get(&(self.facets.undivided(leaf).into_owned(), channel.to_owned()))?;
        let labels = self.chronologies.get(&dated.unit)?;
        Some((labels, dated.direction))
    }

    /// What is done to the records of the view at `leaf` before quantiles count them.
    pub(in crate::frontend) fn quantile_source(&self, leaf: &str) -> Option<&Value> {
        self.quantile_sources
            .get(self.facets.undivided(leaf).as_ref())
    }

    /// The date behind a label of the derived color `field`.
    pub(super) fn color_date(&self, field: &str, label: &str) -> Option<PrimitiveDateTime> {
        let mut keys = self.colors.iter().filter(|key| key.field == field);
        keys.find_map(|key| key.date(label))
    }

    /// Whether the x channel of a unit spec draws a time unit.
    pub(super) fn has_x_time_unit(&self, value: &Value) -> bool {
        value
            .pointer("/encoding/x/field")
            .and_then(Value::as_str)
            .is_some_and(|field| self.x_fields.contains(field))
    }
}

/// The truncated date behind each time-unit label.
pub(in crate::frontend) type LabelDates = HashMap<String, PrimitiveDateTime>;

/// One derived time-unit color channel: the derived field, the field it came from,
/// the truncated date behind each label, and the unit views (as composition paths
/// such as `hconcat[1].layer[0]`, `""` for a single view) that draw it.
#[derive(Clone, Debug, Default)]
pub(in crate::frontend) struct ColorTimeKey {
    pub(in crate::frontend) field: String,
    pub(in crate::frontend) source: String,
    /// One shared map per data table the channel reads (see `apply_time_units`).
    pub(in crate::frontend) dates: Vec<Rc<LabelDates>>,
    pub(in crate::frontend) leaves: Vec<String>,
}

impl ColorTimeKey {
    /// The truncated date behind a label, from whichever table holds it.
    pub(in crate::frontend) fn date(&self, label: &str) -> Option<PrimitiveDateTime> {
        self.dates
            .iter()
            .find_map(|dates| dates.get(label).copied())
    }

    pub(in crate::frontend) fn has_dates(&self) -> bool {
        self.dates.iter().any(|dates| !dates.is_empty())
    }
}

/// The time-unit color channel that `field` names in the unit view at `leaf`.
pub(in crate::frontend) fn color_time_key<'a>(
    keys: &'a ColorTimeKeys,
    field: &str,
    leaf: &str,
) -> Option<&'a ColorTimeKey> {
    let leaf = &*keys.facets.undivided(leaf);
    keys.colors
        .iter()
        .find(|key| key.field == field && key.leaves.iter().any(|path| path == leaf))
}

/// `["hconcat", "1", "layer", "0"]` as the composition path `hconcat[1].layer[0]`.
fn composition_path(path: &[String]) -> String {
    let mut out = String::new();
    let mut parts = path.iter();
    while let Some(part) = parts.next() {
        if !out.is_empty() {
            out.push('.');
        }
        out.push_str(part);
        if part != "spec"
            && let Some(index) = parts.next()
        {
            out.push_str(&format!("[{index}]"));
        }
    }
    out
}

/// Rewrite every `timeUnit` channel of `spec` (unit or composed) into a channel on a
/// derived field, and add the derived field to the inline tables that channel's view
/// draws from.
pub(super) fn apply_time_units(
    spec: &mut Value,
    limits: &crate::guard::InputLimits,
) -> Result<ColorTimeKeys, String> {
    let mut pending = Vec::new();
    let mut color_keys = ColorTimeKeys::default();
    // Runs before the composition preflight, so bound the recursion here too.
    collect_time_units(spec, &mut Vec::new(), 0, limits, &mut pending)?;
    if pending.is_empty() {
        return Ok(color_keys);
    }
    for item in &pending {
        if leaves_draw_geoshapes(spec, &item.view, &item.channel) {
            return Err(format!(
                "encoding.{}.timeUnit is not supported for geoshape",
                item.channel
            ));
        }
    }
    for derivation in pending.iter().map(|item| &item.derivation) {
        let Derivation { field, unit, .. } = derivation;
        let name = format!("{}_{field}", unit.title().replace('-', ""));
        color_keys
            .sources
            .insert(derivation.name(), (field.clone(), name));
        color_keys.units.insert(derivation.name(), unit.clone());
    }
    for item in &mut pending {
        if item.chronological.is_none() {
            continue;
        }
        let (accepting, total) = sortable_leaves(spec, &item.view, &item.channel);
        if accepting.is_empty() {
            item.chronological = None;
            item.drop_sort = true;
        } else if accepting.len() < total {
            item.sorted_leaves = accepting;
        }
    }

    // (data table owner, derivation): each channel only reads and extends the tables its
    // view draws from, so independent concat views keep their own data.
    let mut resolved: Vec<(Vec<String>, Derivation)> = Vec::new();
    let mut owners_of = Vec::with_capacity(pending.len());
    for item in &pending {
        let owners = super::bin::view_tables(spec, &item.view, &item.channel);
        for owner in &owners {
            let name = item.derivation.name();
            match resolved
                .iter()
                .find(|(table, other)| table == owner && other.name() == name)
            {
                Some((_, other)) if *other != item.derivation => {
                    return Err(format!(
                        "field {} is used by timeUnit channels of different types over the same data",
                        bounded_error_fragment(&item.derivation.field)
                    ));
                }
                Some(_) => {}
                None => resolved.push((owner.clone(), item.derivation.clone())),
            }
        }
        owners_of.push(owners);
    }

    // Bound the derived values before allocating them (the row limits run later): each
    // derivation adds one value to every row of its table.
    let mut values = 0usize;
    for (owner, _) in &resolved {
        values = values
            .saturating_add(super::bin::table_at(spec, owner).map_or(0, |records| records.len()));
    }
    if values > limits.max_total_data_points {
        return Err(format!(
            "timeUnit derives {values} values, exceeding max_total_data_points ({})",
            limits.max_total_data_points
        ));
    }

    for (owner, derivation) in &resolved {
        if let Some(records) = super::bin::table_at(spec, owner) {
            add_derived_field(records, derivation)?;
        }
    }

    // (data tables, derived field) -> index into `color_keys.colors`: channels deriving the same
    // field over the same tables share one date map instead of each reading every row.
    let mut shared_keys: Vec<(Vec<Vec<String>>, String, usize)> = Vec::new();
    // (data table, derived field) -> label dates, built once and shared by every key that
    // reads that table, so the maps stay within the derived values counted above.
    let mut table_dates: Vec<(Vec<String>, String, Rc<LabelDates>)> = Vec::new();
    // Chronological labels of each unit, over every table a discrete channel draws from:
    // views that share a scale then list one order whichever dates each of them holds.
    let mut chronologies: BTreeMap<TimeUnit, BTreeMap<PrimitiveDateTime, String>> = BTreeMap::new();
    let mut read_tables: HashSet<(&Vec<String>, &Derivation)> = HashSet::new();
    for (item, owners) in pending.iter().zip(&owners_of) {
        if item.derivation.encoded != Encoded::Label {
            continue;
        }
        let unit = &item.derivation.unit;
        let order = chronologies.entry(unit.clone()).or_default();
        for owner in owners {
            if !read_tables.insert((owner, &item.derivation)) {
                continue;
            }
            for record in super::bin::table_at(spec, owner)
                .into_iter()
                .flatten()
                .filter_map(|record| record.as_object())
            {
                if let Some(truncated) = read_timestamp(record, &item.derivation.field)?
                    .and_then(|timestamp| unit.truncate(timestamp))
                {
                    order
                        .entry(truncated)
                        .or_insert_with(|| unit.label(truncated));
                }
            }
        }
    }
    drop(read_tables);
    color_keys.chronologies = chronologies
        .into_iter()
        .map(|(unit, labels)| {
            let dates = labels.into_iter().map(|(date, label)| {
                let nanos = date.assume_utc().unix_timestamp_nanos();
                (label, (nanos / 1_000_000) as i64)
            });
            (unit.title(), dates.collect())
        })
        .collect();
    let mut written_labels = 0usize;
    for (item, owners) in pending.into_iter().zip(owners_of) {
        let mut leaves = Vec::new();
        if let Some(node) = super::bin::value_at_path(spec, &item.view) {
            let mut found = Vec::new();
            super::bin::inheriting_leaves(node, &item.channel, &mut item.view.clone(), &mut found);
            leaves = found.iter().map(|leaf| composition_path(leaf)).collect();
        }
        color_keys.views.extend(leaves.iter().cloned());
        if item.derivation.encoded == Encoded::Label {
            for leaf in &leaves {
                let dated = DatedChannel {
                    unit: item.derivation.unit.title(),
                    direction: item.chronological,
                };
                color_keys
                    .channels
                    .insert((leaf.clone(), item.channel.clone()), dated);
            }
        }
        if item.channel == "color" {
            let field = item.derivation.name();
            if let Some(&(_, _, index)) = shared_keys
                .iter()
                .find(|(tables, name, _)| *tables == owners && *name == field)
            {
                color_keys.colors[index].leaves.extend(leaves);
            } else {
                shared_keys.push((owners.clone(), field.clone(), color_keys.colors.len()));
                // The source field is kept for every encoding (`order` may name it); the
                // label dates only matter for discrete labels.
                let mut key = ColorTimeKey {
                    field,
                    source: item.derivation.field.clone(),
                    leaves,
                    ..ColorTimeKey::default()
                };
                for owner in owners
                    .iter()
                    .filter(|_| item.derivation.encoded == Encoded::Label)
                {
                    if let Some((_, _, dates)) = table_dates
                        .iter()
                        .find(|(table, name, _)| table == owner && *name == key.field)
                    {
                        key.dates.push(Rc::clone(dates));
                        continue;
                    }
                    let mut dates = HashMap::new();
                    for record in super::bin::table_at(spec, owner)
                        .into_iter()
                        .flatten()
                        .filter_map(|record| record.as_object())
                    {
                        if let Some(truncated) = read_timestamp(record, &item.derivation.field)?
                            .and_then(|timestamp| item.derivation.unit.truncate(timestamp))
                        {
                            dates
                                .entry(item.derivation.unit.label(truncated))
                                .or_insert(truncated);
                        }
                    }
                    let dates = Rc::new(dates);
                    key.dates.push(Rc::clone(&dates));
                    table_dates.push((owner.clone(), key.field.clone(), dates));
                }
                color_keys.colors.push(key);
            }
        }
        // Chronological label order over the tables this channel draws from. Missing dates
        // come before the others.
        let mut missing_dates = false;
        let mut order: BTreeMap<PrimitiveDateTime, String> = BTreeMap::new();
        if item.chronological.is_some() {
            for owner in &owners {
                for record in super::bin::table_at(spec, owner)
                    .into_iter()
                    .flatten()
                    .filter_map(|record| record.as_object())
                {
                    if let Some(truncated) = read_timestamp(record, &item.derivation.field)?
                        .and_then(|timestamp| item.derivation.unit.truncate(timestamp))
                    {
                        order
                            .entry(truncated)
                            .or_insert_with(|| item.derivation.unit.label(truncated));
                    } else {
                        missing_dates = true;
                    }
                }
            }
            // Each view that lists the order gets its own copy: bound them before writing.
            let copies = item.sorted_leaves.len().max(1);
            written_labels = written_labels.saturating_add(order.len().saturating_mul(copies));
            if written_labels > limits.max_total_data_points {
                return Err(format!(
                    "timeUnit sorts list {written_labels} labels, exceeding max_total_data_points ({})",
                    limits.max_total_data_points
                ));
            }
        }
        if item.channel == "x" {
            color_keys.x_fields.insert(item.derivation.name());
        }
        let mut encoding_path = item.view;
        encoding_path.push("encoding".to_owned());
        let Some(channel) = super::bin::object_at_path_mut(spec, &encoding_path)
            .and_then(|encoding| encoding.get_mut(&item.channel))
            .and_then(Value::as_object_mut)
        else {
            continue;
        };
        channel.insert("field".to_owned(), Value::String(item.derivation.name()));
        channel.insert(SOURCE_KEY.to_owned(), Value::String(item.derivation.field));
        if item.drop_sort {
            channel.remove("sort");
        }
        let Some(descending) = item.chronological else {
            continue;
        };
        let mut labels: Vec<Value> = missing_dates
            .then(|| super::missing::NULL_LABEL.to_owned())
            .into_iter()
            .chain(order.into_values())
            .map(Value::String)
            .collect();
        if descending {
            labels.reverse();
        }
        if item.sorted_leaves.is_empty() {
            channel.insert("sort".to_owned(), Value::Array(labels));
            continue;
        }
        // The shared channel keeps no `sort`, so the other layers draw in data order.
        let mut sorted = channel.clone();
        channel.remove("sort");
        sorted.insert("sort".to_owned(), Value::Array(labels));
        for leaf in &item.sorted_leaves {
            let Some(leaf) = super::bin::object_at_path_mut(spec, leaf) else {
                continue;
            };
            if let Some(encoding) = leaf
                .entry("encoding")
                .or_insert_with(|| Value::Object(Map::new()))
                .as_object_mut()
            {
                encoding.insert(item.channel.clone(), Value::Object(sorted.clone()));
            }
        }
    }
    Ok(color_keys)
}

/// Vega-Lite sorts a time unit's labels by the underlying dates, so a missing sort or a
/// bare direction becomes a chronological order: `Some(descending)`. Custom orders,
/// sorts by another channel or field, and `null` stay as written.
fn sort_direction(sort: Option<&Value>) -> Option<bool> {
    let order = match sort {
        None => return Some(false),
        Some(Value::String(order)) => order.as_str(),
        Some(Value::Object(sort)) if sort.len() == 1 => sort.get("order")?.as_str()?,
        Some(_) => return None,
    };
    match order {
        "ascending" => Some(false),
        "descending" => Some(true),
        _ => None,
    }
}

fn collect_time_units(
    node: &mut Value,
    path: &mut Vec<String>,
    depth: usize,
    limits: &crate::guard::InputLimits,
    pending: &mut Vec<PendingTimeUnit>,
) -> Result<(), String> {
    let Some(object) = node.as_object_mut() else {
        return Ok(());
    };
    let is_composition = ["layer", "hconcat", "vconcat", "concat", "spec"]
        .iter()
        .any(|key| object.contains_key(*key));
    let depth = depth + usize::from(is_composition);
    if depth > limits.max_vega_composition_depth {
        return Err(format!(
            "Vega-Lite composition depth {depth} exceeds max_vega_composition_depth ({})",
            limits.max_vega_composition_depth
        ));
    }
    if let Some(Value::Object(encoding)) = object.get_mut("encoding") {
        for (channel_name, channel) in encoding.iter_mut() {
            let Some(channel) = channel.as_object_mut() else {
                continue;
            };
            // An explicit `null` means "no time unit", like Vega-Lite.
            let Some(raw_unit) = channel.remove("timeUnit").filter(|unit| !unit.is_null()) else {
                continue;
            };
            let channel_path = format!("encoding.{channel_name}");
            let unit = parse_time_unit_param(&raw_unit, &channel_path)?;
            let field = channel
                .get("field")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{channel_path}.timeUnit requires a field"))?
                .to_owned();
            if channel.get("type").is_some_and(Value::is_null) {
                channel.remove("type");
            }
            let field_type = channel
                .entry("type")
                .or_insert_with(|| Value::String("temporal".to_owned()));
            let encoded = match field_type.as_str() {
                Some("nominal" | "ordinal") => Encoded::Label,
                Some("quantitative") => Encoded::Millis,
                _ => Encoded::Timestamp,
            };
            if encoded == Encoded::Timestamp {
                write_scale_dates(channel, &unit, is_utc(&raw_unit), &channel_path)?;
            }
            let discrete = encoded == Encoded::Label;
            if discrete && let Some(Value::Array(order)) = channel.get_mut("sort") {
                unit.write_labels(order);
            }
            if discrete
                && let Some(Value::Array(domain)) = channel
                    .get_mut("scale")
                    .and_then(|scale| scale.get_mut("domain"))
            {
                unit.write_domain_labels(domain);
            }
            // Whether the marks that draw this channel honour `sort` is settled once
            // the whole tree is known (see `sortable_leaves`).
            let sortable = SORTABLE_CHANNELS.contains(&channel_name.as_str());
            pending.push(PendingTimeUnit {
                view: path.clone(),
                channel: channel_name.clone(),
                derivation: Derivation {
                    field,
                    unit,
                    encoded,
                },
                chronological: if discrete && sortable {
                    sort_direction(channel.get("sort"))
                } else {
                    None
                },
                sorted_leaves: Vec::new(),
                drop_sort: false,
            });
        }
    }
    for key in ["layer", "hconcat", "vconcat", "concat"] {
        if let Some(Value::Array(children)) = object.get_mut(key) {
            for (index, child) in children.iter_mut().enumerate() {
                path.push(key.to_owned());
                path.push(index.to_string());
                collect_time_units(child, path, depth, limits, pending)?;
                path.truncate(path.len() - 2);
            }
        }
    }
    if let Some(child) = object.get_mut("spec") {
        path.push("spec".to_owned());
        collect_time_units(child, path, depth, limits, pending)?;
        path.pop();
    }
    Ok(())
}

/// Whether a `timeUnit` asks for UTC, which makes its scale a `utc` one.
fn is_utc(unit: &Value) -> bool {
    let name = unit.as_str().or_else(|| unit.get("unit")?.as_str());
    name.is_some_and(|name| name.starts_with("utc")) || unit.get("utc") == Some(&Value::Bool(true))
}

/// Turn the dates in the `scale` of a temporal channel into milliseconds. With a single unit
/// they may be numbers or names of it, such as a year.
fn write_scale_dates(
    channel: &mut serde_json::Map<String, Value>,
    unit: &TimeUnit,
    utc: bool,
    path: &str,
) -> Result<(), String> {
    let Some(Value::Object(scale)) = channel.get_mut("scale") else {
        return Ok(());
    };
    let name = unit.title();
    if utc && scale.get("type").is_none_or(Value::is_null) {
        scale.insert("type".to_owned(), "utc".into());
    }
    for key in ["domain", "domainMin", "domainMax"] {
        let dates = match scale.get_mut(key) {
            Some(Value::Array(dates)) => &mut dates[..],
            Some(date) if key != "domain" => std::slice::from_mut(date),
            _ => continue,
        };
        for date in dates.iter_mut().filter(|date| !date.is_null()) {
            *date = super::transform::temporal_value(date, &name)
                .map_err(|error| format!("{path}.scale.{key}: {error}"))?
                .into();
        }
    }
    Ok(())
}

/// The unit views that draw `channel` from the view at `view` and read
/// `encoding.<channel>.sort`, and how many views draw it in all. A generated sort on a
/// layer parent would otherwise reach marks that reject it.
fn sortable_leaves(spec: &Value, view: &[String], channel: &str) -> (Vec<Vec<String>>, usize) {
    use super::bin::inheriting_leaves;
    let Some(node) = super::bin::value_at_path(spec, view) else {
        return (Vec::new(), 0);
    };
    let mut leaves = Vec::new();
    inheriting_leaves(node, channel, &mut view.to_vec(), &mut leaves);
    let total = leaves.len();
    leaves.retain(|leaf| leaf_accepts_sort(spec, leaf, channel));
    (leaves, total)
}

/// Whether the mark at `leaf` honours `encoding.<channel>.sort`.
fn leaf_accepts_sort(spec: &Value, leaf: &[String], channel: &str) -> bool {
    let Some(mark) = super::bin::value_at_path(spec, leaf)
        .and_then(Value::as_object)
        .and_then(mark_name)
    else {
        return false;
    };
    if UNSORTED_MARKS.contains(&mark) {
        return false;
    }
    // The temporal x of a line / area / trail is continuous and rejects `sort`.
    let temporal = inherited_channel(spec, leaf, "x")
        .and_then(|x| x.get("type"))
        .and_then(Value::as_str)
        == Some("temporal");
    !(temporal && channel != "color" && matches!(mark, "line" | "area" | "trail"))
}

/// Whether a geoshape draws `channel` from the view at `view`. Geoshape reads its
/// values from GeoJSON Feature properties, which the derived fields do not reach.
fn leaves_draw_geoshapes(spec: &Value, view: &[String], channel: &str) -> bool {
    use super::bin::{inheriting_leaves, value_at_path};
    let Some(node) = value_at_path(spec, view) else {
        return false;
    };
    let mut leaves = Vec::new();
    inheriting_leaves(node, channel, &mut view.to_vec(), &mut leaves);
    leaves.iter().any(|leaf| {
        value_at_path(spec, leaf)
            .and_then(Value::as_object)
            .and_then(mark_name)
            == Some("geoshape")
    })
}

/// The `channel` the unit view at `leaf` encodes: its own, or the nearest ancestor's.
fn inherited_channel<'a>(spec: &'a Value, leaf: &[String], channel: &str) -> Option<&'a Value> {
    (0..=leaf.len()).rev().find_map(|len| {
        super::bin::value_at_path(spec, &leaf[..len])?
            .get("encoding")?
            .get(channel)
    })
}

fn mark_name(object: &Map<String, Value>) -> Option<&str> {
    match object.get("mark")? {
        Value::String(name) => Some(name),
        Value::Object(mark) => mark.get("type")?.as_str(),
        _ => None,
    }
}

/// The date that the time unit `raw` makes of `field` in each record, in Unix milliseconds,
/// with its label.
pub(super) fn record_dates(
    records: &[&Map<String, Value>],
    field: &str,
    raw: &Value,
    path: &str,
) -> Result<Vec<Option<(i64, String)>>, String> {
    let unit = parse_time_unit_param(raw, path)?;
    let date = |record: &&Map<String, Value>| {
        let truncated = read_timestamp(record, field)?.and_then(|date| unit.truncate(date));
        Ok(truncated.map(|date| {
            let nanos = date.assume_utc().unix_timestamp_nanos();
            ((nanos / 1_000_000) as i64, unit.label(date))
        }))
    };
    records.iter().map(date).collect()
}

pub(super) fn parse_time_unit_param(raw: &Value, path: &str) -> Result<TimeUnit, String> {
    match raw {
        Value::String(unit) => TimeUnit::parse(unit, path),
        Value::Object(params) => {
            for key in params.keys() {
                if !matches!(key.as_str(), "unit" | "utc") {
                    return Err(format!(
                        "{path}.timeUnit.{} is not supported",
                        bounded_error_fragment(key)
                    ));
                }
            }
            if params
                .get("utc")
                .is_some_and(|utc| !utc.is_null() && !utc.is_boolean())
            {
                return Err(format!("{path}.timeUnit.utc must be a boolean"));
            }
            let unit = params
                .get("unit")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{path}.timeUnit.unit must be a string"))?;
            TimeUnit::parse(unit, path)
        }
        _ => Err(format!("{path}.timeUnit must be a string or an object")),
    }
}

/// Extend every record of one table with the derived field.
fn add_derived_field(records: &mut [Value], derivation: &Derivation) -> Result<(), String> {
    let name = derivation.name();
    if records.iter().any(|record| record.get(&name).is_some()) {
        return Err(format!(
            "data field {} collides with the field timeUnit derives; rename it",
            bounded_error_fragment(&name)
        ));
    }
    // Without the field anywhere, derive nothing, for the parsers to report the typo.
    if records
        .iter()
        .all(|record| record.get(&derivation.field).is_none())
    {
        return Ok(());
    }
    for record in records.iter_mut().filter_map(Value::as_object_mut) {
        let Some(truncated) = read_timestamp(record, &derivation.field)?
            .and_then(|timestamp| derivation.unit.truncate(timestamp))
        else {
            // Vega derives null from a missing timestamp.
            record.insert(name.clone(), Value::Null);
            continue;
        };
        let value = match derivation.encoded {
            Encoded::Label => Value::String(derivation.unit.label(truncated)),
            Encoded::Timestamp => Value::String(rfc3339(truncated)),
            Encoded::Millis => {
                let millis = truncated.assume_utc().unix_timestamp_nanos() / 1_000_000;
                Value::from(i64::try_from(millis).map_err(|_| {
                    format!(
                        "timeUnit value of {} is out of range",
                        bounded_error_fragment(&derivation.field)
                    )
                })?)
            }
        };
        record.insert(name.clone(), value);
    }
    Ok(())
}

/// A record's timestamp: a date string or epoch milliseconds. Missing, null and empty
/// values yield no derived value.
pub(super) fn read_timestamp(
    record: &Map<String, Value>,
    field: &str,
) -> Result<Option<OffsetDateTime>, String> {
    let millis = match record.get(field) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(raw)) if raw.is_empty() => return Ok(None),
        Some(value) => vega_millis(field, value)?,
    };
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis) * 1_000_000)
        .map(Some)
        .map_err(|_| {
            format!(
                "field {} timestamp is outside the supported range",
                bounded_error_fragment(field)
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::InputLimits;
    use serde_json::json;

    fn at(raw: &str) -> OffsetDateTime {
        let millis = crate::temporal::vega_date_millis("t", raw).unwrap();
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis) * 1_000_000).unwrap()
    }

    fn unit(raw: &str) -> TimeUnit {
        TimeUnit::parse(raw, "encoding.x").unwrap()
    }

    #[test]
    fn parses_composite_units_in_canonical_order() {
        assert_eq!(
            unit("yearmonthdate").0,
            [Part::Year, Part::Month, Part::Date]
        );
        assert_eq!(unit("utcdayofyear").0, [Part::DayOfYear]);
        assert_eq!(
            unit("hoursminutesseconds").0,
            [Part::Hours, Part::Minutes, Part::Seconds]
        );
        for bad in [
            "",
            "monthyear",
            "yearyear",
            "week",
            "yearweek",
            "binnedyear",
            "decade",
        ] {
            assert!(TimeUnit::parse(bad, "encoding.x").is_err(), "{bad}");
        }
    }

    #[test]
    fn truncates_like_vega_lite() {
        let t = at("2021-08-19T13:45:30.250Z");
        let cases = [
            ("year", "2021-01-01T00:00:00.000Z"),
            ("quarter", "2012-07-01T00:00:00.000Z"),
            ("yearquarter", "2021-07-01T00:00:00.000Z"),
            ("month", "2012-08-01T00:00:00.000Z"),
            ("yearmonth", "2021-08-01T00:00:00.000Z"),
            ("date", "2012-01-19T00:00:00.000Z"),
            ("monthdate", "2012-08-19T00:00:00.000Z"),
            // 2021-08-19 is a Thursday: day 4 from Sunday.
            ("day", "2012-01-05T00:00:00.000Z"),
            ("dayofyear", "2012-08-18T00:00:00.000Z"),
            ("hours", "2012-01-01T13:00:00.000Z"),
            ("hoursminutes", "2012-01-01T13:45:00.000Z"),
            (
                "yearmonthdatehoursminutesseconds",
                "2021-08-19T13:45:30.000Z",
            ),
            ("secondsmilliseconds", "2012-01-01T00:00:30.250Z"),
        ];
        for (raw, expected) in cases {
            assert_eq!(rfc3339(unit(raw).truncate(t).unwrap()), expected, "{raw}");
        }
    }

    #[test]
    fn labels_follow_vega_lite_default_formats() {
        let t = at("2021-08-09T07:05:03.004Z");
        let cases = [
            ("year", "2021"),
            ("quarter", "Q3"),
            ("yearquarter", "2021 Q3"),
            ("month", "Aug"),
            ("yearmonth", "Aug 2021"),
            ("yearmonthdate", "Aug 09, 2021"),
            ("monthdate", "Aug 09"),
            ("date", "09"),
            ("day", "Mon"),
            ("hours", "07:00"),
            ("minutes", "00:05"),
            ("seconds", ":03"),
            ("milliseconds", ".004"),
            ("hoursminutes", "07:05"),
            ("yearmonthdatehours", "Aug 09, 2021 07:00"),
            ("minutesseconds", "00:05:03"),
        ];
        for (raw, expected) in cases {
            let unit = unit(raw);
            assert_eq!(unit.label(unit.truncate(t).unwrap()), expected, "{raw}");
        }
    }

    #[test]
    fn rewrites_channels_and_data() {
        let mut spec = json!({
            "data": {"values": [
                {"date": "2021-03-05", "v": 1},
                {"date": "2021-01-20", "v": 2},
                {"date": "2020-03-01", "v": 3},
                {"date": null, "v": 4}
            ]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "date", "timeUnit": "month", "type": "ordinal"},
                "y": {"field": "v", "type": "quantitative"},
                "color": {"field": "date", "timeUnit": {"unit": "utcyear"}}
            }
        });
        apply_time_units(&mut spec, &InputLimits::default()).unwrap();
        assert_eq!(
            spec["encoding"]["x"],
            json!({"field": "date (month)", SOURCE_KEY: "date", "type": "ordinal", "sort": ["null", "Jan", "Mar"]})
        );
        assert_eq!(
            spec["encoding"]["color"],
            json!({"field": "date (year)", SOURCE_KEY: "date", "type": "temporal"})
        );
        let records = spec["data"]["values"].as_array().unwrap();
        assert_eq!(records[0]["date (month)"], "Mar");
        assert_eq!(records[0]["date (year)"], "2021-01-01T00:00:00.000Z");
        assert_eq!(records[2]["date (year)"], "2020-01-01T00:00:00.000Z");
        assert_eq!(records[3].get("date (month)"), Some(&Value::Null));
    }

    #[test]
    fn layered_data_and_explicit_sort_are_respected() {
        let mut spec = json!({
            "data": {"values": [{"t": 1_609_459_200_000_i64}]},
            "layer": [
                {"mark": "line", "encoding": {
                    "x": {"field": "t", "timeUnit": "yearmonth", "type": "temporal"}}},
                {"mark": "rule", "encoding": {
                    "x": {"field": "t", "timeUnit": "month", "type": "ordinal"}}},
                {"mark": "bar", "encoding": {
                    "x": {"field": "t", "timeUnit": "month", "type": "ordinal",
                          "sort": ["Feb", "Jan"]}}},
                {"mark": "bar", "encoding": {
                    "x": {"field": "t", "timeUnit": "month", "type": "ordinal",
                          "sort": "descending"}}}
            ]
        });
        apply_time_units(&mut spec, &InputLimits::default()).unwrap();
        assert_eq!(
            spec["data"]["values"][0]["t (year-month)"],
            "2021-01-01T00:00:00.000Z"
        );
        assert_eq!(spec["data"]["values"][0]["t (month)"], "Jan");
        // A missing sort or a bare direction becomes the chronological label order; a
        // custom order is kept.
        assert_eq!(spec["layer"][1]["encoding"]["x"]["sort"], json!(["Jan"]));
        assert_eq!(
            spec["layer"][2]["encoding"]["x"]["sort"],
            json!(["Feb", "Jan"])
        );
        assert_eq!(spec["layer"][3]["encoding"]["x"]["sort"], json!(["Jan"]));
    }

    #[test]
    fn rejects_invalid_time_units() {
        for encoding in [
            json!({"x": {"timeUnit": "month"}}),
            json!({"x": {"field": "d", "timeUnit": "fortnight"}}),
            json!({"x": {"field": "d", "timeUnit": {"unit": "month", "step": 2}}}),
            json!({"x": {"field": "d", "timeUnit": 3}}),
        ] {
            let mut spec = json!({"mark": "bar", "encoding": encoding});
            assert!(
                apply_time_units(&mut spec, &InputLimits::default()).is_err(),
                "{spec}"
            );
        }
        let mut spec = json!({
            "data": {"values": [{"d": true}]},
            "mark": "bar",
            "encoding": {"x": {"field": "d", "timeUnit": "month"}}
        });
        assert!(apply_time_units(&mut spec, &InputLimits::default()).is_err());
    }

    #[test]
    fn concat_views_derive_only_their_own_data() {
        let mut spec = json!({"hconcat": [
            {"data": {"values": [{"d": "2021-03-05"}, {"d": "2021-01-02"}]},
             "mark": "bar",
             "encoding": {"x": {"field": "d", "timeUnit": "month", "type": "ordinal"}}},
            {"data": {"values": [{"d": "not a date"}]},
             "mark": "bar",
             "encoding": {"x": {"field": "d", "type": "nominal"}}}
        ]});
        apply_time_units(&mut spec, &InputLimits::default()).unwrap();
        assert_eq!(spec["hconcat"][0]["data"]["values"][0]["d (month)"], "Mar");
        assert_eq!(
            spec["hconcat"][0]["encoding"]["x"]["sort"],
            json!(["Jan", "Mar"])
        );
        assert!(
            spec["hconcat"][1]["data"]["values"][0]
                .get("d (month)")
                .is_none()
        );
    }

    #[test]
    fn layer_children_that_re_encode_the_channel_keep_their_data_out() {
        let mut spec = json!({
            "data": {"values": [{"d": "2021-02-01"}]},
            "encoding": {"x": {"field": "d", "timeUnit": "month", "type": "ordinal"}},
            "layer": [
                {"mark": "bar"},
                {"data": {"values": [{"d": "2021-07-01", "k": "x"}]},
                 "mark": "bar", "encoding": {"x": {"field": "k", "type": "nominal"}}}
            ]
        });
        apply_time_units(&mut spec, &InputLimits::default()).unwrap();
        assert_eq!(spec["encoding"]["x"]["sort"], json!(["Feb"]));
        assert!(
            spec["layer"][1]["data"]["values"][0]
                .get("d (month)")
                .is_none()
        );
    }

    #[test]
    fn bounds_depth_and_rows_before_deriving() {
        let mut nested =
            json!({"mark": "bar", "encoding": {"x": {"field": "d", "timeUnit": "year"}}});
        for _ in 0..4 {
            nested = json!({"layer": [nested]});
        }
        let shallow = InputLimits {
            max_vega_composition_depth: 3,
            ..InputLimits::default()
        };
        let err = apply_time_units(&mut nested.clone(), &shallow).unwrap_err();
        assert!(err.contains("max_vega_composition_depth"), "{err}");

        let mut spec = json!({
            "data": {"values": [{"d": "2021-01-01"}, {"d": "2022-01-01"}, {"d": "2023-01-01"}]},
            "mark": "bar",
            "encoding": {"x": {"field": "d", "timeUnit": "year"}}
        });
        let few = InputLimits {
            max_total_data_points: 2,
            ..InputLimits::default()
        };
        let err = apply_time_units(&mut spec, &few).unwrap_err();
        assert!(err.contains("max_total_data_points"), "{err}");

        // Every derivation over the same rows counts: 2 rows x 2 units > 3.
        let mut spec = json!({
            "data": {"values": [{"d": "2021-01-01"}, {"d": "2022-01-01"}]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "d", "timeUnit": "year", "type": "ordinal"},
                "color": {"field": "d", "timeUnit": "month", "type": "nominal"}
            }
        });
        let three = InputLimits {
            max_total_data_points: 3,
            ..InputLimits::default()
        };
        let err = apply_time_units(&mut spec, &three).unwrap_err();
        assert!(err.contains("max_total_data_points"), "{err}");
    }

    #[test]
    fn rejects_derived_field_collisions() {
        let mut spec = json!({
            "data": {"values": [{"d": "2021-01-01", "d (year)": 5}]},
            "mark": "bar",
            "encoding": {"x": {"field": "d", "timeUnit": "year"}}
        });
        let err = apply_time_units(&mut spec, &InputLimits::default()).unwrap_err();
        assert!(err.contains("collides"), "{err}");

        let mut spec = json!({
            "data": {"values": [{"d": "2021-01-01"}]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "d", "timeUnit": "year", "type": "temporal"},
                "color": {"field": "d", "timeUnit": "year", "type": "nominal"}
            }
        });
        let err = apply_time_units(&mut spec, &InputLimits::default()).unwrap_err();
        assert!(err.contains("different types"), "{err}");
    }

    #[test]
    fn sorts_only_reach_marks_that_read_them() {
        // A layer parent's discrete time unit drawn by an image gets no sort.
        let mut spec = json!({
            "data": {"values": [{"d": "2021-03-01"}, {"d": "2021-01-01"}]},
            "encoding": {"x": {"field": "d", "timeUnit": "month", "type": "ordinal"}},
            "layer": [{"mark": "image"}]
        });
        apply_time_units(&mut spec, &InputLimits::default()).unwrap();
        assert!(spec["encoding"]["x"].get("sort").is_none());

        // ... while one drawn only by bars does.
        let mut spec = json!({
            "data": {"values": [{"d": "2021-03-01"}, {"d": "2021-01-01"}]},
            "encoding": {"x": {"field": "d", "timeUnit": "month", "type": "ordinal"}},
            "layer": [{"mark": "bar"}, {"mark": {"type": "line"}}, {"mark": "rule"}]
        });
        apply_time_units(&mut spec, &InputLimits::default()).unwrap();
        assert_eq!(spec["encoding"]["x"]["sort"], json!(["Jan", "Mar"]));

        // A bar layered with an image gets the order on its own copy of the channel; the
        // shared channel and the image keep data order.
        let mut spec = json!({
            "data": {"values": [{"d": "2021-03-01"}, {"d": "2021-01-01"}, {"d": "2020-12-01"}]},
            "encoding": {"x": {"field": "d", "timeUnit": "month", "type": "ordinal"}},
            "layer": [{"mark": "bar"}, {"mark": "image"}]
        });
        apply_time_units(&mut spec, &InputLimits::default()).unwrap();
        assert!(spec["encoding"]["x"].get("sort").is_none());
        assert_eq!(
            spec["layer"][0]["encoding"]["x"],
            json!({"field": "d (month)", SOURCE_KEY: "d", "type": "ordinal", "sort": ["Jan", "Mar", "Dec"]})
        );
        assert!(spec["layer"][1].get("encoding").is_none());

        // Ranged bars take the order on their position channels and on color.
        let mut spec = json!({
            "data": {"values": [{"d": "2021-03-01", "a": 1, "b": 2}]},
            "mark": "bar",
            "encoding": {
                "y": {"field": "d", "timeUnit": "month", "type": "ordinal"},
                "x": {"field": "a", "type": "quantitative"},
                "x2": {"field": "b"},
                "color": {"field": "d", "timeUnit": "month", "type": "ordinal"}
            }
        });
        apply_time_units(&mut spec, &InputLimits::default()).unwrap();
        assert_eq!(spec["encoding"]["y"]["sort"], json!(["Mar"]));
        assert_eq!(spec["encoding"]["color"]["sort"], json!(["Mar"]));
        // So do range areas, which become error bands (also with an inherited y2).
        for spec in [
            json!({"data": {"values": [{"d": "2021-03-01", "lo": 1, "hi": 2}]},
                   "mark": "area",
                   "encoding": {"x": {"field": "d", "timeUnit": "month", "type": "ordinal"},
                                "y": {"field": "lo"}, "y2": {"field": "hi"}}}),
            json!({"data": {"values": [{"d": "2021-03-01", "lo": 1, "hi": 2}]},
                   "encoding": {"x": {"field": "d", "timeUnit": "month", "type": "ordinal"},
                                "y": {"field": "lo"}, "y2": {"field": "hi"}},
                   "layer": [{"mark": "area"}]}),
        ] {
            let mut spec = spec;
            apply_time_units(&mut spec, &InputLimits::default()).unwrap();
            assert_eq!(spec["encoding"]["x"]["sort"], json!(["Mar"]), "{spec}");
        }

        // Temporal line / area / trail views sort their colors.
        for mark in ["line", "area", "trail"] {
            let mut spec = json!({
                "data": {"values": [{"t": "2021-03-01", "v": 1}]},
                "mark": mark,
                "encoding": {
                    "x": {"field": "t", "type": "temporal"},
                    "y": {"field": "v", "type": "quantitative"},
                    "color": {"field": "t", "timeUnit": "month", "type": "ordinal"}
                }
            });
            apply_time_units(&mut spec, &InputLimits::default()).unwrap();
            assert_eq!(spec["encoding"]["color"]["sort"], json!(["Mar"]), "{mark}");
        }
    }

    #[test]
    fn geoshapes_reject_time_units() {
        for spec in [
            json!({"mark": "geoshape", "encoding": {
                "color": {"field": "d", "timeUnit": "month", "type": "ordinal"}}}),
            json!({"encoding": {"color": {"field": "d", "timeUnit": "month", "type": "ordinal"}},
                   "layer": [{"mark": {"type": "geoshape"}}]}),
        ] {
            let err = apply_time_units(&mut spec.clone(), &InputLimits::default()).unwrap_err();
            assert!(err.contains("geoshape"), "{err}");
        }
    }
}
