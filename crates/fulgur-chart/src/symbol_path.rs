//! Point symbols drawn from a path: SVG path strings, and the Vega symbols without a shape of
//! their own in [`crate::ir::DatasetPointStyle`].
//!
//! A path is in units of half the side of the symbol's area, as in Vega: a symbol of size `s`
//! scales it by `sqrt(s) / 2`.

use crate::num::fmt_num;

/// The longest path string that is read.
pub const MAX_PATH_BYTES: usize = 16_384;
/// The largest coordinate of a path. The symbols of a chart are a few units wide.
const MAX_COORDINATE: f64 = 1e4;

type Position = (f64, f64);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    Move(Position),
    Line(Position),
    Curve(Position, Position, Position),
    Close,
}

/// A symbol as absolute lines and cubic curves around its center.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolPath {
    commands: Vec<Command>,
    /// Half the side of the square around the center that holds the whole path.
    reach: f64,
    /// The left, top, right and bottom ends of the path.
    bounds: [f64; 4],
}

impl Eq for SymbolPath {}

impl SymbolPath {
    /// A closed polygon.
    pub(crate) fn polygon(points: &[Position]) -> Self {
        let mut commands: Vec<Command> = points.iter().copied().map(Command::Line).collect();
        if let Some(first) = commands.first_mut() {
            *first = Command::Move(points[0]);
        }
        commands.push(Command::Close);
        Self::new(commands)
    }

    fn new(commands: Vec<Command>) -> Self {
        let mut reach = 0.0_f64;
        let mut bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut cover = |(x, y): Position| {
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x),
                bounds[3].max(y),
            ];
        };
        let (mut start, mut at) = ((0.0, 0.0), (0.0, 0.0));
        for command in &commands {
            for (x, y) in command.positions() {
                reach = reach.max(x.abs()).max(y.abs());
            }
            match *command {
                Command::Move(end) => (start, at) = (end, end),
                Command::Line(end) => at = end,
                Command::Curve(first, second, end) => {
                    for x in turns([at.0, first.0, second.0, end.0]) {
                        cover((x, at.1));
                    }
                    for y in turns([at.1, first.1, second.1, end.1]) {
                        cover((at.0, y));
                    }
                    at = end;
                }
                Command::Close => at = start,
            }
            if !matches!(command, Command::Close) {
                cover(at);
            }
        }
        Self {
            commands,
            reach,
            bounds,
        }
    }

    /// Read an SVG path as Vega does.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        if text.len() > MAX_PATH_BYTES {
            return Err(format!("is longer than {MAX_PATH_BYTES} bytes"));
        }
        let mut reader = Reader {
            rest: text.trim_start(),
        };
        let mut pen = Pen::default();
        while let Some(letter) = reader.rest.chars().next() {
            if pen.commands.is_empty() && !matches!(letter, 'M' | 'm') {
                return Err("must start with a move (M)".into());
            }
            reader.rest = reader.rest[letter.len_utf8()..].trim_start();
            pen.draw(letter, &mut reader)?;
        }
        if pen.commands.is_empty() {
            return Err("is empty".into());
        }
        let is_far = |command: &Command| {
            let mut positions = command.positions();
            positions
                .any(|(x, y)| x.is_nan() || y.is_nan() || x.abs().max(y.abs()) > MAX_COORDINATE)
        };
        if pen.commands.iter().any(is_far) {
            return Err(format!("has a coordinate past {MAX_COORDINATE}"));
        }
        Ok(Self::new(pen.commands))
    }

    /// How many lines, curves and moves drawing the symbol takes.
    pub(crate) fn len(&self) -> usize {
        self.commands.len()
    }

    pub(crate) fn reach(&self) -> f64 {
        self.reach
    }

    /// The left, top, right and bottom ends of the symbol around its center.
    pub(crate) fn bounds(&self) -> [f64; 4] {
        self.bounds
    }

    /// The path data of the symbol at `(cx, cy)`, `scale` times as large.
    pub(crate) fn data(&self, cx: f64, cy: f64, scale: f64) -> String {
        let mut data = String::with_capacity(self.commands.len() * 24);
        for command in &self.commands {
            if !data.is_empty() {
                data.push(' ');
            }
            data.push(match command {
                Command::Move(_) => 'M',
                Command::Line(_) => 'L',
                Command::Curve(..) => 'C',
                Command::Close => 'Z',
            });
            for (x, y) in command.positions() {
                for value in [cx + x * scale, cy + y * scale] {
                    data.push(' ');
                    data.push_str(&fmt_num(value));
                }
            }
        }
        data
    }
}

/// Where one coordinate of a cubic curve turns back.
fn turns([start, first, second, end]: [f64; 4]) -> impl Iterator<Item = f64> {
    let a = end - start + 3.0 * (first - second);
    let b = start + second - 2.0 * first;
    let c = start - first;
    let size = start
        .abs()
        .max(first.abs())
        .max(second.abs())
        .max(end.abs());
    let at = if a.abs() > size * 1e-12 {
        let root = (b * b + c * a).sqrt();
        [(-b + root) / a, (-b - root) / a]
    } else {
        [0.5 * c / b, 0.0]
    };
    // A curve that never turns gives no number here.
    at.into_iter()
        .filter(|t| *t > 0.0 && *t < 1.0)
        .map(move |t| {
            let s = 1.0 - t;
            s * s * s * start + 3.0 * s * s * t * first + 3.0 * s * t * t * second + t * t * t * end
        })
}

impl Command {
    fn positions(&self) -> impl Iterator<Item = Position> + use<> {
        match *self {
            Self::Move(end) | Self::Line(end) => [Some(end), None, None],
            Self::Curve(first, second, end) => [Some(first), Some(second), Some(end)],
            Self::Close => [None; 3],
        }
        .into_iter()
        .flatten()
    }
}

/// What the previous command was, for the smooth curves that go on from it.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Cubic,
    Quadratic,
    Other,
}

struct Pen {
    commands: Vec<Command>,
    at: Position,
    start: Position,
    control: Position,
    previous: Kind,
}

impl Default for Pen {
    fn default() -> Self {
        Self {
            commands: Vec::new(),
            at: (0.0, 0.0),
            start: (0.0, 0.0),
            control: (0.0, 0.0),
            previous: Kind::Other,
        }
    }
}

impl Pen {
    /// Draw a command and its repetitions.
    fn draw(&mut self, letter: char, reader: &mut Reader<'_>) -> Result<(), String> {
        let mut kind = letter.to_ascii_lowercase();
        let is_relative = letter.is_ascii_lowercase();
        loop {
            // The start of the relative coordinates.
            let origin = if is_relative { self.at } else { (0.0, 0.0) };
            let position = |reader: &mut Reader<'_>| -> Result<Position, String> {
                Ok((origin.0 + reader.number()?, origin.1 + reader.number()?))
            };
            let mut previous = Kind::Other;
            match kind {
                'm' => {
                    self.at = position(reader)?;
                    self.start = self.at;
                    self.commands.push(Command::Move(self.at));
                    // More coordinates are lines.
                    kind = 'l';
                }
                'l' => self.line(position(reader)?),
                'h' => self.line((origin.0 + reader.number()?, self.at.1)),
                'v' => self.line((self.at.0, origin.1 + reader.number()?)),
                'c' => {
                    let first = position(reader)?;
                    self.curve(first, position(reader)?, position(reader)?);
                    previous = Kind::Cubic;
                }
                's' => {
                    let first = self.reflected(Kind::Cubic);
                    self.curve(first, position(reader)?, position(reader)?);
                    previous = Kind::Cubic;
                }
                'q' => {
                    let control = position(reader)?;
                    self.quadratic(control, position(reader)?);
                    previous = Kind::Quadratic;
                }
                't' => {
                    let control = self.reflected(Kind::Quadratic);
                    self.quadratic(control, position(reader)?);
                    previous = Kind::Quadratic;
                }
                'a' => {
                    let radii = (reader.number()?, reader.number()?);
                    let rotation = reader.number()?;
                    let flags = (reader.flag()?, reader.flag()?);
                    self.arc(radii, rotation, flags, position(reader)?);
                }
                'z' => {
                    self.at = self.start;
                    // Closing a closed path again draws nothing.
                    if self.commands.last() != Some(&Command::Close) {
                        self.commands.push(Command::Close);
                    }
                }
                _ => return Err(format!("has an unknown command {letter:?}")),
            }
            self.previous = previous;
            if kind == 'z' || !reader.has_number() {
                return Ok(());
            }
        }
    }

    fn line(&mut self, end: Position) {
        self.at = end;
        self.commands.push(Command::Line(end));
    }

    fn curve(&mut self, first: Position, second: Position, end: Position) {
        self.at = end;
        self.control = second;
        self.commands.push(Command::Curve(first, second, end));
    }

    fn quadratic(&mut self, control: Position, end: Position) {
        let toward = |from: Position| {
            (
                from.0 + (control.0 - from.0) * 2.0 / 3.0,
                from.1 + (control.1 - from.1) * 2.0 / 3.0,
            )
        };
        self.curve(toward(self.at), toward(end), end);
        self.control = control;
    }

    /// The first control point of a smooth curve.
    fn reflected(&self, kind: Kind) -> Position {
        if self.previous == kind {
            let (x, y) = self.at;
            (2.0 * x - self.control.0, 2.0 * y - self.control.1)
        } else {
            self.at
        }
    }

    /// An arc of an ellipse, as curves of at most a quarter turn (SVG 1.1, appendix F.6).
    fn arc(
        &mut self,
        (rx, ry): Position,
        rotation: f64,
        (large, sweep): (bool, bool),
        end: Position,
    ) {
        let start = self.at;
        let (mut rx, mut ry) = (rx.abs(), ry.abs());
        if start == end {
            return;
        }
        if rx == 0.0 || ry == 0.0 {
            self.line(end);
            return;
        }
        let (sin, cos) = rotation.to_radians().sin_cos();
        let half = ((start.0 - end.0) / 2.0, (start.1 - end.1) / 2.0);
        let (x, y) = (cos * half.0 + sin * half.1, cos * half.1 - sin * half.0);
        let excess = (x / rx).powi(2) + (y / ry).powi(2);
        if excess > 1.0 {
            rx *= excess.sqrt();
            ry *= excess.sqrt();
        }
        let distance = (x / rx).powi(2) + (y / ry).powi(2);
        let mut factor = (1.0 / distance - 1.0).max(0.0).sqrt();
        if large == sweep {
            factor = -factor;
        }
        let (center_x, center_y) = (factor * rx * y / ry, -factor * ry * x / rx);
        let middle = ((start.0 + end.0) / 2.0, (start.1 + end.1) / 2.0);
        let from = ((y - center_y) / ry).atan2((x - center_x) / rx);
        let to = ((-y - center_y) / ry).atan2((-x - center_x) / rx);
        let mut turn = to - from;
        if sweep && turn < 0.0 {
            turn += std::f64::consts::TAU;
        } else if !sweep && turn > 0.0 {
            turn -= std::f64::consts::TAU;
        }
        let place = |x: f64, y: f64| {
            let (x, y) = (center_x + rx * x, center_y + ry * y);
            (middle.0 + cos * x - sin * y, middle.1 + sin * x + cos * y)
        };
        let parts = (turn.abs() / std::f64::consts::FRAC_PI_2 - 1e-9)
            .ceil()
            .max(1.0);
        let step = turn / parts;
        let handle = 4.0 / 3.0 * (step / 4.0).tan();
        // At most four parts.
        for part in 0..parts as usize {
            let angle = from + step * part as f64;
            let ((sin_a, cos_a), (sin_b, cos_b)) = (angle.sin_cos(), (angle + step).sin_cos());
            let is_last = part + 1 == parts as usize;
            self.curve(
                place(cos_a - handle * sin_a, sin_a + handle * cos_a),
                place(cos_b + handle * sin_b, sin_b - handle * cos_b),
                if is_last { end } else { place(cos_b, sin_b) },
            );
        }
    }
}

/// The numbers of a path string.
struct Reader<'a> {
    rest: &'a str,
}

impl Reader<'_> {
    fn has_number(&self) -> bool {
        self.rest
            .starts_with(|next: char| next.is_ascii_digit() || matches!(next, '+' | '-' | '.'))
    }

    fn skip(&mut self, length: usize) {
        self.rest = self.rest[length..].trim_start();
        if let Some(rest) = self.rest.strip_prefix(',') {
            self.rest = rest.trim_start();
        }
    }

    fn number(&mut self) -> Result<f64, String> {
        let bytes = self.rest.as_bytes();
        let digits = |mut index: usize| {
            while bytes.get(index).is_some_and(u8::is_ascii_digit) {
                index += 1;
            }
            index
        };
        let sign = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
        let mut end = digits(sign);
        if bytes.get(end) == Some(&b'.') {
            end = digits(end + 1);
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            let exponent = digits(end + 1 + sign);
            if exponent > end + 1 + sign {
                end = exponent;
            }
        }
        let value = self.rest[..end].parse::<f64>();
        let value = value.map_err(|_| "misses a number".to_owned())?;
        self.skip(end);
        Ok(value)
    }

    /// The flags of an arc need no space between them.
    fn flag(&mut self) -> Result<bool, String> {
        let flag = match self.rest.as_bytes().first() {
            Some(b'0') => false,
            Some(b'1') => true,
            _ => return Err("has an arc flag other than 0 and 1".into()),
        };
        self.skip(1);
        Ok(flag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(path: &str) -> String {
        SymbolPath::parse(path).unwrap().data(0.0, 0.0, 1.0)
    }

    #[test]
    fn reads_relative_and_repeated_commands() {
        assert_eq!(data("m1 2 3-4z"), "M 1 2 L 4 -2 Z");
        assert_eq!(data("M1,2H5v.5.5l-1-1"), "M 1 2 L 5 2 L 5 2.5 L 5 3 L 4 2");
        assert_eq!(data("M1 1l1 1zl2 0"), "M 1 1 L 2 2 Z L 3 1");
        assert_eq!(
            data("M0 0C0 1 1 1 1 0s1-1 1 0"),
            "M 0 0 C 0 1 1 1 1 0 C 1 -1 2 -1 2 0"
        );
        assert_eq!(data("M1 1h1zzz"), "M 1 1 L 2 1 Z");
        assert_eq!(data("M0 0t3 0"), "M 0 0 C 0 0 1 0 3 0");
        assert_eq!(data("M0 0q1.5 3 3 0"), "M 0 0 C 1 2 2 2 3 0");
    }

    #[test]
    fn reads_arcs() {
        assert_eq!(
            data("M1 0a1 1 0 01-1 1"),
            "M 1 0 C 1 0.55 0.55 1 0 1",
            "the flags stand together"
        );
        assert_eq!(data("M0 0A0 1 0 0 0 3 0"), "M 0 0 L 3 0");
        let circle = SymbolPath::parse("M-1 0A1 1 0 1 0 1 0A1 1 0 1 0 -1 0Z").unwrap();
        assert_eq!(circle.len(), 6);
        assert!((circle.reach() - 1.0).abs() < 1e-9);
        for (end, expected) in circle.bounds().into_iter().zip([-1.0, -1.0, 1.0, 1.0]) {
            assert!((end - expected).abs() < 1e-3, "{end} {expected}");
        }
        // The control points of a curve are not part of it.
        let curve = SymbolPath::parse("M0 0Q1 2 2 0").unwrap();
        assert_eq!(curve.bounds(), [0.0, 0.0, 2.0, 1.0]);
        // A curve after a closed line starts where that line did.
        let curve = SymbolPath::parse("M0 1L0 -1ZC0 2 0 2 0 1").unwrap();
        assert_eq!(curve.bounds(), [0.0, -1.0, 0.0, 1.75]);
        // A radius that is too short grows.
        assert_eq!(data("M-1 0A.1.1 0 0 1 1 0"), data("M-1 0A1 1 0 0 1 1 0"));
    }

    #[test]
    fn rejects_what_is_no_path() {
        for path in [
            "",
            " ",
            "star",
            "L1 1",
            "M1",
            "M1 1 2",
            "M1 1x",
            "M1 1a1 1 0 2 0 1 1",
            "M1e9 0",
            "M1e999 0",
            "Mé",
        ] {
            assert!(SymbolPath::parse(path).is_err(), "{path:?}");
        }
        // Vega skips a last comma.
        assert_eq!(data("M1 1,"), "M 1 1");
        assert!(SymbolPath::parse(&"M0 0".repeat(MAX_PATH_BYTES)).is_err());
    }
}
