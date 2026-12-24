use std::f64::consts::{E, PI, TAU};

#[cfg(test)]
const MAX_CALC_HISTORY: usize = 4;

#[cfg(test)]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CalcHistoryEntry {
    pub expr: String,
    pub result: String,
}

#[cfg(test)]
#[derive(Clone, Debug, Default)]
pub struct CalcState {
    pub input: String,
    pub output: String,
    pub history: Vec<CalcHistoryEntry>,
}

#[cfg(test)]
impl CalcState {
    pub fn evaluate_and_record(&mut self, expr: &str) -> Result<String, String> {
        let trimmed = expr.trim();
        self.input = expr.to_owned();
        if trimmed.is_empty() {
            self.output.clear();
            return Err("Empty expression".to_owned());
        }
        let val = evaluate_expression(trimmed)?;
        let formatted = format_calc_result(val);
        self.output = formatted.clone();
        self.history.retain(|entry| entry.expr != trimmed);
        self.history.insert(
            0,
            CalcHistoryEntry {
                expr: trimmed.to_owned(),
                result: formatted.clone(),
            },
        );
        self.history.truncate(MAX_CALC_HISTORY);
        Ok(formatted)
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    Bang,
    LParen,
    RParen,
}

/// Evaluates scientific & financial math expressions (`200+10%`, `1250*15%`, `2^10`, `sqrt(2)`, `5!`).
pub fn evaluate_expression(input: &str) -> Result<f64, String> {
    let tokens = tokenize(input)?;
    if tokens.is_empty() {
        return Err("Empty expression".to_owned());
    }
    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
    };
    let val = parser.parse_expr()?;
    if parser.pos < parser.tokens.len() {
        return Err("Unexpected trailing token".to_owned());
    }
    if !val.is_finite() {
        return Err("Result is not finite".to_owned());
    }
    Ok(val)
}

pub fn format_calc_result(val: f64) -> String {
    if !val.is_finite() {
        return "Err".to_owned();
    }
    let clean = if val.abs() < 1e-12 { 0.0 } else { val };
    if clean.fract().abs() < 1e-10 && clean.abs() < 1e15 {
        return format!("{}", clean.round() as i64);
    }
    if clean.abs() >= 1e12 || (clean != 0.0 && clean.abs() < 1e-6) {
        return format!("{clean:.6e}");
    }
    let s = format!("{clean:.8}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if ch == '0' && i + 2 <= bytes.len() {
            let next = (bytes[i + 1] as char).to_ascii_lowercase();
            if next == 'x' {
                let start = i + 2;
                let mut end = start;
                while end < bytes.len() && (bytes[end] as char).is_ascii_hexdigit() {
                    end += 1;
                }
                if end == start {
                    return Err("Invalid hex literal".to_owned());
                }
                let v = u64::from_str_radix(&input[start..end], 16)
                    .map_err(|_| "Hex overflow".to_owned())?;
                tokens.push(Token::Num(v as f64));
                i = end;
                continue;
            }
            if next == 'b' {
                let start = i + 2;
                let mut end = start;
                while end < bytes.len() && matches!(bytes[end] as char, '0' | '1') {
                    end += 1;
                }
                if end == start {
                    return Err("Invalid binary literal".to_owned());
                }
                let v = u64::from_str_radix(&input[start..end], 2)
                    .map_err(|_| "Binary overflow".to_owned())?;
                tokens.push(Token::Num(v as f64));
                i = end;
                continue;
            }
        }
        if ch.is_ascii_digit()
            || (ch == '.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            while i < bytes.len() && (bytes[i] as char).is_ascii_digit() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] as char == '.' {
                i += 1;
                while i < bytes.len() && (bytes[i] as char).is_ascii_digit() {
                    i += 1;
                }
            }
            if i < bytes.len() && matches!(bytes[i] as char, 'e' | 'E') {
                let exp_pos = i;
                i += 1;
                if i < bytes.len() && matches!(bytes[i] as char, '+' | '-') {
                    i += 1;
                }
                let digits_start = i;
                while i < bytes.len() && (bytes[i] as char).is_ascii_digit() {
                    i += 1;
                }
                if digits_start == i {
                    i = exp_pos;
                }
            }
            let num: f64 = input[start..i]
                .parse()
                .map_err(|_| "Invalid number".to_owned())?;
            tokens.push(Token::Num(num));
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            while i < bytes.len()
                && ((bytes[i] as char).is_ascii_alphanumeric() || bytes[i] == b'_')
            {
                i += 1;
            }
            tokens.push(Token::Ident(input[start..i].to_ascii_lowercase()));
            continue;
        }
        let tok = match ch {
            '+' => Token::Plus,
            '-' => Token::Minus,
            '*' | '×' => Token::Star,
            '/' | '÷' => Token::Slash,
            '%' => Token::Percent,
            '^' => Token::Caret,
            '!' => Token::Bang,
            '(' => Token::LParen,
            ')' => Token::RParen,
            _ => return Err(format!("Unknown character '{ch}'")),
        };
        tokens.push(tok);
        i += 1;
    }

    Ok(tokens)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek_next(&self) -> Option<&Token> {
        self.tokens.get(self.pos + 1)
    }

    fn consume(&mut self) -> Option<Token> {
        let tok = self.tokens.get(self.pos).cloned();
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn parse_expr(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_term()?;
        while let Some(op) = self.peek().cloned() {
            match op {
                Token::Plus | Token::Minus => {
                    self.consume();
                    let (rhs, is_pct) = self.parse_term_percent_flag()?;
                    let adj = if is_pct { lhs * rhs } else { rhs };
                    lhs = if matches!(op, Token::Plus) {
                        lhs + adj
                    } else {
                        lhs - adj
                    };
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_term_percent_flag(&mut self) -> Result<(f64, bool), String> {
        let start = self.pos;
        let val = self.parse_term()?;
        let ended_with_pct =
            self.pos > start && matches!(self.tokens.get(self.pos - 1), Some(Token::Percent));
        Ok((val, ended_with_pct))
    }

    fn parse_term(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_power()?;
        loop {
            match self.peek() {
                Some(Token::Star) => {
                    self.consume();
                    lhs *= self.parse_power()?;
                }
                Some(Token::Slash) => {
                    self.consume();
                    let rhs = self.parse_power()?;
                    if rhs == 0.0 {
                        return Err("Division by zero".to_owned());
                    }
                    lhs /= rhs;
                }
                Some(Token::Percent) => {
                    // Distinguish postfix percent (`1250 * 15%`) from modulo (`10 % 3`):
                    // modulo applies only when another factor starts immediately after `%`.
                    let starts_factor = matches!(
                        self.peek_next(),
                        Some(
                            Token::Num(_)
                                | Token::Ident(_)
                                | Token::LParen
                                | Token::Minus
                                | Token::Plus
                        )
                    );
                    if starts_factor {
                        self.consume();
                        let rhs = self.parse_power()?;
                        if rhs == 0.0 {
                            return Err("Modulo by zero".to_owned());
                        }
                        lhs %= rhs;
                    } else {
                        break;
                    }
                }
                Some(Token::Ident(_) | Token::LParen) => {
                    // Implicit multiplication like `2pi` or `2(3+4)`
                    lhs *= self.parse_power()?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_power(&mut self) -> Result<f64, String> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.consume();
            let exp = self.parse_power()?;
            Ok(base.powf(exp))
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(Token::Plus) => {
                self.consume();
                self.parse_unary()
            }
            Some(Token::Minus) => {
                self.consume();
                Ok(-self.parse_unary()?)
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<f64, String> {
        let mut val = self.parse_primary()?;
        loop {
            match self.peek() {
                Some(Token::Percent) => {
                    let starts_factor = matches!(
                        self.peek_next(),
                        Some(
                            Token::Num(_)
                                | Token::Ident(_)
                                | Token::LParen
                                | Token::Minus
                                | Token::Plus
                        )
                    );
                    if starts_factor {
                        break;
                    }
                    self.consume();
                    val /= 100.0;
                }
                Some(Token::Bang) => {
                    self.consume();
                    if val < 0.0 || val > 20.0 || val.fract().abs() > 1e-9 {
                        return Err("Factorial expects 0..=20".to_owned());
                    }
                    let n = val.round() as u64;
                    let mut fact = 1u64;
                    for k in 2..=n {
                        fact = fact.saturating_mul(k);
                    }
                    val = fact as f64;
                }
                _ => break,
            }
        }
        Ok(val)
    }

    fn parse_primary(&mut self) -> Result<f64, String> {
        match self.consume() {
            Some(Token::Num(n)) => Ok(n),
            Some(Token::LParen) => {
                let v = self.parse_expr()?;
                if !matches!(self.consume(), Some(Token::RParen)) {
                    return Err("Missing ')'".to_owned());
                }
                Ok(v)
            }
            Some(Token::Ident(name)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.consume();
                    let arg = self.parse_expr()?;
                    if !matches!(self.consume(), Some(Token::RParen)) {
                        return Err("Missing ')'".to_owned());
                    }
                    eval_function(&name, arg)
                } else {
                    match name.as_str() {
                        "pi" => Ok(PI),
                        "tau" => Ok(TAU),
                        "e" => Ok(E),
                        _ => Err(format!("Unknown symbol '{name}'")),
                    }
                }
            }
            _ => Err("Expected number or '('".to_owned()),
        }
    }
}

fn eval_function(name: &str, arg: f64) -> Result<f64, String> {
    let val = match name {
        "sqrt" => {
            if arg < 0.0 {
                return Err("Negative sqrt".to_owned());
            }
            arg.sqrt()
        }
        "abs" => arg.abs(),
        "sin" => (arg * PI / 180.0).sin(),
        "cos" => (arg * PI / 180.0).cos(),
        "tan" => (arg * PI / 180.0).tan(),
        "sinr" => arg.sin(),
        "cosr" => arg.cos(),
        "tanr" => arg.tan(),
        "ln" => {
            if arg <= 0.0 {
                return Err("Log domain error".to_owned());
            }
            arg.ln()
        }
        "log" | "log10" => {
            if arg <= 0.0 {
                return Err("Log domain error".to_owned());
            }
            arg.log10()
        }
        "log2" => {
            if arg <= 0.0 {
                return Err("Log domain error".to_owned());
            }
            arg.log2()
        }
        "floor" => arg.floor(),
        "ceil" => arg.ceil(),
        "round" => arg.round(),
        _ => return Err(format!("Unknown function '{name}'")),
    };
    Ok(val)
}

/// Evaluates text conversions such as `100 km to mi`, `72 f to c`, or `2.5 gb to mb`.
pub fn convert_text_query(query: &str) -> Option<String> {
    let lower = query.trim().to_ascii_lowercase();
    let (lhs, rhs) = lower
        .split_once(" to ")
        .or_else(|| lower.split_once(" in "))?;
    let mut parts = lhs.split_whitespace();
    let num_str = parts.next()?;
    let from_unit = parts.next().unwrap_or("");
    let (value, from_u): (f64, &str) = if from_unit.is_empty() {
        let split = num_str.find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')?;
        (num_str[..split].parse().ok()?, num_str[split..].trim())
    } else {
        (num_str.parse().ok()?, from_unit)
    };
    let to_u = rhs.trim();
    convert_units(value, from_u, to_u).map(|out| {
        format!(
            "{} {} = {} {}",
            format_calc_result(value),
            from_u,
            format_calc_result(out),
            to_u
        )
    })
}

pub fn convert_units(value: f64, from: &str, to: &str) -> Option<f64> {
    let f = from.to_ascii_lowercase();
    let t = to.to_ascii_lowercase();

    // Temperature special-case (non-linear)
    if matches!(f.as_str(), "c" | "celsius")
        || matches!(f.as_str(), "f" | "fahrenheit")
        || matches!(f.as_str(), "k" | "kelvin")
    {
        let celsius = match f.as_str() {
            "c" | "celsius" => value,
            "f" | "fahrenheit" => (value - 32.0) * 5.0 / 9.0,
            "k" | "kelvin" => value - 273.15,
            _ => return None,
        };
        return match t.as_str() {
            "c" | "celsius" => Some(celsius),
            "f" | "fahrenheit" => Some(celsius * 9.0 / 5.0 + 32.0),
            "k" | "kelvin" => Some(celsius + 273.15),
            _ => None,
        };
    }

    let factor_len = |u: &str| match u {
        "m" | "meter" | "meters" => Some(1.0),
        "km" => Some(1_000.0),
        "cm" => Some(0.01),
        "mm" => Some(0.001),
        "mi" | "mile" | "miles" => Some(1_609.344),
        "ft" | "foot" | "feet" => Some(0.3048),
        "in" | "inch" | "inches" => Some(0.0254),
        "yd" => Some(0.9144),
        _ => None,
    };
    if let (Some(a), Some(b)) = (factor_len(&f), factor_len(&t)) {
        return Some(value * a / b);
    }

    let factor_mass = |u: &str| match u {
        "kg" => Some(1_000.0),
        "g" => Some(1.0),
        "mg" => Some(0.001),
        "lb" | "lbs" => Some(453.592_37),
        "oz" => Some(28.349_523),
        _ => None,
    };
    if let (Some(a), Some(b)) = (factor_mass(&f), factor_mass(&t)) {
        return Some(value * a / b);
    }

    let factor_data = |u: &str| match u {
        "b" | "bytes" => Some(1.0),
        "kb" => Some(1_024.0),
        "mb" => Some(1_048_576.0),
        "gb" => Some(1_073_741_824.0),
        "tb" => Some(1_099_511_627_776.0),
        _ => None,
    };
    if let (Some(a), Some(b)) = (factor_data(&f), factor_data(&t)) {
        return Some(value * a / b);
    }

    let factor_speed = |u: &str| match u {
        "mps" | "m/s" => Some(1.0),
        "kmh" | "km/h" | "kph" => Some(1.0 / 3.6),
        "mph" => Some(0.447_04),
        "kt" | "knots" => Some(0.514_444),
        _ => None,
    };
    if let (Some(a), Some(b)) = (factor_speed(&f), factor_speed(&t)) {
        return Some(value * a / b);
    }

    None
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ColorPickResult {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub hex: String,
    pub rgb_css: String,
    pub hsl_css: String,
    pub contrast_white: String,
    pub contrast_black: String,
}

/// Formats an RGB triplet into `#RRGGBB`, `rgb(...)`, `hsl(...)`, and black/white WCAG contrast ratios.
pub fn analyze_color(r: u8, g: u8, b: u8) -> ColorPickResult {
    let hex = format!("#{r:02X}{g:02X}{b:02X}");
    let rgb_css = format!("rgb({r}, {g}, {b})");
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max_c = rf.max(gf).max(bf);
    let min_c = rf.min(gf).min(bf);
    let l = (max_c + min_c) * 0.5;
    let d = max_c - min_c;
    let (h, s) = if d < 1e-5 {
        (0.0, 0.0)
    } else {
        let s = if l > 0.5 {
            d / (2.0 - max_c - min_c)
        } else {
            d / (max_c + min_c)
        };
        let mut h = if (max_c - rf).abs() < 1e-5 {
            (gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }
        } else if (max_c - gf).abs() < 1e-5 {
            (bf - rf) / d + 2.0
        } else {
            (rf - gf) / d + 4.0
        };
        h /= 6.0;
        (h * 360.0, s * 100.0)
    };
    let hsl_css = format!(
        "hsl({:.0}, {:.0}%, {:.0}%)",
        h.round(),
        s.round(),
        (l * 100.0).round()
    );

    let lin = |u: f32| {
        if u <= 0.03928 {
            u / 12.92
        } else {
            ((u + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum = 0.2126 * lin(rf) + 0.7152 * lin(gf) + 0.0722 * lin(bf);
    let cw = 1.05 / (lum + 0.05);
    let cb = (lum + 0.05) / 0.05;
    ColorPickResult {
        r,
        g,
        b,
        hex,
        rgb_css,
        hsl_css,
        contrast_white: format!("W {cw:.1}:1"),
        contrast_black: format!("B {cb:.1}:1"),
    }
}

#[cfg(test)]
pub fn format_utc_offset_hm(utc_hour: u16, utc_min: u16, offset_minutes: i32) -> (u8, u8, i32) {
    let utc_total = (utc_hour as i32) * 60 + (utc_min as i32);
    let shifted = utc_total + offset_minutes;
    let day_delta = shifted.div_euclid(1440);
    let mod_min = shifted.rem_euclid(1440);
    ((mod_min / 60) as u8, (mod_min % 60) as u8, day_delta)
}

#[cfg(test)]
mod tests {
    use super::{
        CalcState, convert_text_query, convert_units, evaluate_expression, format_calc_result,
        format_utc_offset_hm,
    };

    #[test]
    fn calculator_evaluates_financial_scientific_and_radices() {
        assert_eq!(
            format_calc_result(evaluate_expression("1250*15%").unwrap()),
            "187.5"
        );
        assert_eq!(
            format_calc_result(evaluate_expression("200+10%").unwrap()),
            "220"
        );
        assert_eq!(
            format_calc_result(evaluate_expression("200-10%").unwrap()),
            "180"
        );
        assert_eq!(
            format_calc_result(evaluate_expression("2^10").unwrap()),
            "1024"
        );
        assert_eq!(
            format_calc_result(evaluate_expression("5!").unwrap()),
            "120"
        );
        assert_eq!(
            format_calc_result(evaluate_expression("0xFF + 0b101").unwrap()),
            "260"
        );
        assert!((evaluate_expression("sin(30)").unwrap() - 0.5).abs() < 1e-9);
        assert!((evaluate_expression("sqrt(2)").unwrap() - std::f64::consts::SQRT_2).abs() < 1e-9);
    }

    #[test]
    fn calc_history_caps_at_four_and_dedups() {
        let mut calc = CalcState::default();
        for idx in 1..=6 {
            let _ = calc.evaluate_and_record(&format!("{idx}+1"));
        }
        assert_eq!(calc.history.len(), 4);
        assert_eq!(calc.history[0].expr, "6+1");
        assert_eq!(calc.history[0].result, "7");
    }

    #[test]
    fn unit_and_timezone_conversions_are_accurate() {
        assert!((convert_units(100.0, "c", "f").unwrap() - 212.0).abs() < 1e-9);
        assert!((convert_units(1.0, "gb", "mb").unwrap() - 1024.0).abs() < 1e-9);
        assert!(
            convert_text_query("10 km to mi")
                .unwrap()
                .contains("6.2137")
        );
        assert_eq!(format_utc_offset_hm(23, 0, 330), (4, 30, 1));
        assert_eq!(format_utc_offset_hm(1, 0, -300), (20, 0, -1));

        let color = super::analyze_color(76, 201, 240);
        assert_eq!(color.hex, "#4CC9F0");
        assert_eq!(color.rgb_css, "rgb(76, 201, 240)");
    }
}
