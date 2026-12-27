//! Parser literałów CoffeeScript z plików danych YASB (`cards-common.coffee`, `cards-en.coffee`).
//!
//! Obsługuje tylko podzbiór potrzebny do danych: obiekty z wcięciami (`klucz: wartość`),
//! obiekty `{ }`, tablice `[ ]` (separatory: przecinek albo nowa linia), napisy `"…"`, `'…'`,
//! `"""…"""`, `'''…'''`, liczby, `true`/`false`/`null` i ich odpowiedniki, identyfikatory
//! (np. `exportObj.Upgrade`) jako wartość nieprzezroczystą oraz funkcje (`(a) ->`), których
//! ciało jest pomijane bez wykonywania. Kod nigdy nie jest uruchamiany.
//!
//! Błędy w pojedynczym wpisie są zbierane (`file:linia:kolumna: opis`), a parser przechodzi
//! do następnego wpisu na tym samym lub mniejszym wcięciu.

/// Wartość literału.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Str(String),
    Int(i64),
    /// Liczba niecałkowita w zapisie źródłowym (bez konwersji na float).
    Num(String),
    Bool(bool),
    Null,
    Array(Vec<Value>),
    /// Pary w kolejności z pliku; przy powtórzonym kluczu obowiązuje ostatni (jak w JS).
    Object(Vec<(String, Value)>),
    /// Funkcja; ciało pominięte.
    Func,
    /// Identyfikator lub ścieżka z kropkami, np. `exportObj.Upgrade`.
    Ident(String),
}

impl Value {
    /// Wartość klucza w obiekcie (ostatnie wystąpienie).
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(v) => v.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, Value)]> {
        match self {
            Value::Object(v) => Some(v),
            _ => None,
        }
    }

    /// Napis albo lista napisów (np. `faction`, `keyword`).
    pub fn str_list(&self) -> Vec<String> {
        match self {
            Value::Str(s) => vec![s.clone()],
            Value::Array(v) => v
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// Wynik parsowania: wartość (może być niepełna) i lista błędów.
#[derive(Debug)]
pub struct Parsed {
    pub value: Value,
    pub errors: Vec<String>,
}

/// Znajduje linię, której treść (bez wcięcia i komentarza) to dokładnie `header`
/// (np. `exportObj.basicCardData = ->` albo `pilot_translations =`), i parsuje wartość
/// zapisaną w kolejnych liniach z większym wcięciem.
pub fn parse_block(text: &str, file: &str, header: &str) -> Result<Parsed, String> {
    let mut offset = 0;
    let mut found = None;
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        if content.trim() == header {
            found = Some((offset + content.len(), line.len() - line.trim_start().len()));
            break;
        }
        offset += line.len();
    }
    let (pos, indent) = found.ok_or_else(|| format!("{file}: brak linii `{header}`"))?;
    let mut p = Parser {
        s: text.as_bytes(),
        pos,
        file,
        errors: Vec::new(),
        depth: 0,
    };
    let value = match p.parse_value(indent) {
        Ok(v) => v,
        Err(e) => {
            p.errors.push(e);
            Value::Null
        }
    };
    Ok(Parsed {
        value,
        errors: p.errors,
    })
}

/// Parsuje cały tekst jako jedną wartość (do testów i małych fragmentów).
pub fn parse_value_str(text: &str) -> Parsed {
    let mut p = Parser {
        s: text.as_bytes(),
        pos: 0,
        file: "<tekst>",
        errors: Vec::new(),
        depth: 0,
    };
    p.skip_ws_all();
    let value = if p.peek_key() {
        let col = p.col();
        p.parse_implicit_object(col)
    } else {
        match p.parse_value(0) {
            Ok(v) => v,
            Err(e) => {
                p.errors.push(e);
                Value::Null
            }
        }
    };
    Parsed {
        value,
        errors: p.errors,
    }
}

struct Parser<'a> {
    s: &'a [u8],
    pos: usize,
    file: &'a str,
    errors: Vec<String>,
    depth: usize,
}

/// Największe zagnieżdżenie wartości (ochrona stosu przed złośliwym wejściem).
pub const MAX_DEPTH: usize = 32;

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$' || b == b'@'
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    fn peek_at(&self, n: usize) -> Option<u8> {
        self.s.get(self.pos + n).copied()
    }

    fn starts(&self, pat: &str) -> bool {
        self.s[self.pos..].starts_with(pat.as_bytes())
    }

    fn line_start(&self, pos: usize) -> usize {
        self.s[..pos]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |i| i + 1)
    }

    fn col(&self) -> usize {
        self.pos - self.line_start(self.pos)
    }

    /// Wcięcie linii zawierającej `pos`.
    fn indent_at(&self, pos: usize) -> usize {
        let ls = self.line_start(pos);
        self.s[ls..]
            .iter()
            .take_while(|&&b| b == b' ' || b == b'\t')
            .count()
    }

    fn at_line_content_start(&self) -> bool {
        self.col() == self.indent_at(self.pos)
    }

    fn err(&self, msg: impl AsRef<str>) -> String {
        let line = self.s[..self.pos].iter().filter(|&&b| b == b'\n').count() + 1;
        format!(
            "{}:{}:{}: {}",
            self.file,
            line,
            self.col() + 1,
            msg.as_ref()
        )
    }

    /// Spacje i komentarz `#` do końca linii (bez nowej linii).
    fn skip_ws_inline(&mut self) {
        while let Some(b) = self.peek() {
            match b {
                b' ' | b'\t' | b'\r' => self.pos += 1,
                b'#' if !self.starts("###") => {
                    while let Some(b) = self.peek() {
                        if b == b'\n' {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                _ => break,
            }
        }
    }

    /// Białe znaki z nowymi liniami, komentarze `#` i bloki `###`.
    fn skip_ws_all(&mut self) {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r' | b'\n') => self.pos += 1,
                Some(b'#') if self.starts("###") => {
                    self.pos += 3;
                    while self.pos < self.s.len() && !self.starts("###") {
                        self.pos += 1;
                    }
                    self.pos = (self.pos + 3).min(self.s.len());
                }
                Some(b'#') => self.skip_ws_inline(),
                _ => break,
            }
        }
    }

    fn at_line_end(&mut self) -> bool {
        self.skip_ws_inline();
        matches!(self.peek(), None | Some(b'\n'))
    }

    /// Przesuwa do początku pierwszej linii (po bieżącej) o wcięciu `<= indent`
    /// (puste linie i komentarze się nie liczą).
    fn skip_deeper_lines(&mut self, indent: usize) {
        // Do końca bieżącej linii.
        while let Some(b) = self.peek() {
            self.pos += 1;
            if b == b'\n' {
                break;
            }
        }
        while self.pos < self.s.len() {
            let ls = self.pos;
            let ind = self.indent_at(ls);
            let rest = &self.s[ls + ind..];
            let blank = rest
                .first()
                .is_none_or(|&b| b == b'\n' || b == b'\r' || b == b'#');
            if !blank && ind <= indent {
                return;
            }
            while let Some(b) = self.peek() {
                self.pos += 1;
                if b == b'\n' {
                    break;
                }
            }
        }
    }

    /// Czy w bieżącej pozycji zaczyna się `klucz:`.
    fn peek_key(&self) -> bool {
        let mut i = self.pos;
        let s = self.s;
        match s.get(i) {
            Some(b'"') | Some(b'\'') => {
                let q = s[i];
                i += 1;
                while i < s.len() && s[i] != q && s[i] != b'\n' {
                    if s[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                if s.get(i) != Some(&q) {
                    return false;
                }
                i += 1;
            }
            Some(&b) if is_ident_start(b) || b.is_ascii_digit() => {
                while i < s.len() && is_ident(s[i]) {
                    i += 1;
                }
            }
            _ => return false,
        }
        while i < s.len() && (s[i] == b' ' || s[i] == b'\t') {
            i += 1;
        }
        s.get(i) == Some(&b':') && s.get(i + 1) != Some(&b':')
    }

    fn parse_key(&mut self) -> Result<String, String> {
        let key = match self.peek() {
            Some(b'"') | Some(b'\'') => self.parse_string()?,
            Some(b) if is_ident_start(b) || b.is_ascii_digit() => {
                let st = self.pos;
                while self.peek().is_some_and(is_ident) {
                    self.pos += 1;
                }
                String::from_utf8_lossy(&self.s[st..self.pos]).into_owned()
            }
            _ => return Err(self.err("oczekiwano klucza")),
        };
        self.skip_ws_inline();
        if self.peek() != Some(b':') {
            return Err(self.err(format!("oczekiwano `:` po kluczu `{key}`")));
        }
        self.pos += 1;
        Ok(key)
    }

    /// Wartość po kluczu lub elemencie tablicy; `owner` to wcięcie linii właściciela.
    fn parse_value(&mut self, owner: usize) -> Result<Value, String> {
        if self.depth >= MAX_DEPTH {
            return Err(self.err(format!("zagnieżdżenie większe niż {MAX_DEPTH}")));
        }
        self.depth += 1;
        let r = self.parse_value_inner(owner);
        self.depth -= 1;
        r
    }

    fn parse_value_inner(&mut self, owner: usize) -> Result<Value, String> {
        if self.at_line_end() {
            let save = self.pos;
            self.skip_ws_all();
            if self.pos >= self.s.len() || self.indent_at(self.pos) <= owner {
                self.pos = save;
                return Err(self.err("brak wartości"));
            }
            if self.peek_key() {
                let col = self.col();
                return Ok(self.parse_implicit_object(col));
            }
            return self.parse_value(owner);
        }
        let b = self.peek().unwrap_or(0);
        match b {
            b'"' | b'\'' => {
                let st = self.parse_string()?;
                self.string_method(st).map(Value::Str)
            }
            b'[' => self.parse_array(),
            b'{' => self.parse_braced(),
            b'(' => self.parse_func(owner),
            b'-' | b'=' if self.peek_at(1) == Some(b'>') => self.parse_func(owner),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ if is_ident_start(b) => {
                if self.peek_key() {
                    let col = self.col();
                    return Ok(self.parse_implicit_object(col));
                }
                self.parse_ident()
            }
            _ => Err(self.err(format!("nieoczekiwany znak `{}`", b as char))),
        }
    }

    /// `'Napis'.canonicalize()`: jedyna metoda używana w danych YASB (np. `applies_condition`).
    /// Liczona funkcją `yasb::canonicalize` (ta sama reguła co w YASB), nic nie jest wykonywane.
    fn string_method(&mut self, s: String) -> Result<String, String> {
        if self.peek() != Some(b'.') {
            return Ok(s);
        }
        if self.starts(".canonicalize()") {
            self.pos += ".canonicalize()".len();
            return Ok(super::canonicalize(&s));
        }
        Err(self.err("metoda napisu nieobsługiwana (znana tylko `.canonicalize()`)"))
    }

    /// Do najbliższego `,`, `]`, `}` lub końca linii poza napisami i nawiasami.
    fn skip_to_sep(&mut self) {
        let mut depth = 0i32;
        while let Some(b) = self.peek() {
            match b {
                b'\n' => return,
                b'"' | b'\'' => {
                    let q = b;
                    self.pos += 1;
                    while let Some(c) = self.peek() {
                        if c == b'\n' {
                            break;
                        }
                        self.pos += 1;
                        if c == b'\\' {
                            self.pos += 1;
                        } else if c == q {
                            break;
                        }
                    }
                    continue;
                }
                b'[' | b'{' | b'(' => depth += 1,
                b']' | b'}' | b')' if depth > 0 => depth -= 1,
                b',' | b']' | b'}' if depth == 0 => return,
                _ => {}
            }
            self.pos += 1;
        }
    }

    /// Po elemencie tablicy lub wartości w `{ }`: przecinek, koniec linii albo nawias zamykający.
    fn expect_sep(&mut self) {
        self.skip_ws_inline();
        match self.peek() {
            Some(b',') => self.pos += 1,
            None | Some(b'\n') | Some(b']') | Some(b'}') => {}
            Some(_) => {
                let e = self.err("oczekiwano `,` albo końca linii");
                self.errors.push(e);
                self.skip_to_sep();
            }
        }
    }

    fn parse_implicit_object(&mut self, ind: usize) -> Value {
        let mut out = Vec::new();
        let mut first = true;
        loop {
            // Przy końcu obiektu pozycja wraca przed białe znaki, żeby wołający zobaczył koniec linii.
            let save = self.pos;
            self.skip_ws_all();
            if self.pos >= self.s.len() {
                break;
            }
            if self.at_line_content_start() || first {
                let c = self.col();
                if c < ind {
                    self.pos = save;
                    break;
                }
                if c > ind && self.at_line_content_start() {
                    let e = self.err("nieoczekiwane wcięcie");
                    self.errors.push(e);
                    self.skip_deeper_lines(ind);
                    continue;
                }
            }
            first = false;
            if !self.peek_key() {
                self.pos = save;
                break;
            }
            let key_indent = self.indent_at(self.pos);
            let start = self.pos;
            let r = self.parse_key().and_then(|k| {
                let v = self.parse_value(key_indent)?;
                Ok((k, v))
            });
            match r {
                Ok(kv) => out.push(kv),
                Err(e) => {
                    self.errors.push(e);
                    if self.pos == start {
                        self.pos += 1;
                    }
                    self.skip_deeper_lines(key_indent);
                    continue;
                }
            }
            if self.at_line_end() {
                continue;
            }
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') | Some(b']') => break,
                _ => {
                    let e = self.err("oczekiwano końca linii po wartości");
                    self.errors.push(e);
                    self.skip_deeper_lines(key_indent);
                }
            }
        }
        Value::Object(out)
    }

    fn parse_braced(&mut self) -> Result<Value, String> {
        let open = self.pos;
        self.pos += 1;
        let mut out = Vec::new();
        loop {
            self.skip_ws_all();
            match self.peek() {
                None => {
                    self.pos = open;
                    return Err(self.err("niezamknięty `{`"));
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(out));
                }
                Some(b',') => {
                    self.pos += 1;
                    continue;
                }
                _ => {}
            }
            let key_indent = self.indent_at(self.pos);
            let start = self.pos;
            let r = self.parse_key().and_then(|k| {
                let v = self.parse_value(key_indent)?;
                Ok((k, v))
            });
            match r {
                Ok(kv) => out.push(kv),
                Err(e) => {
                    self.errors.push(e);
                    if self.pos == start {
                        self.pos += 1;
                    }
                    self.skip_deeper_lines(key_indent);
                    continue;
                }
            }
            self.expect_sep();
        }
    }

    fn parse_array(&mut self) -> Result<Value, String> {
        let open = self.pos;
        self.pos += 1;
        let mut out = Vec::new();
        loop {
            self.skip_ws_all();
            match self.peek() {
                None => {
                    self.pos = open;
                    return Err(self.err("niezamknięty `[`"));
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(out));
                }
                Some(b',') => {
                    self.pos += 1;
                    continue;
                }
                _ => {}
            }
            let owner = self.indent_at(self.pos);
            let start = self.pos;
            match self.parse_value(owner) {
                Ok(v) => out.push(v),
                Err(e) => {
                    self.errors.push(e);
                    if self.pos == start {
                        self.pos += 1;
                    }
                    self.skip_to_sep();
                    continue;
                }
            }
            self.expect_sep();
        }
    }

    /// `(a, b) ->`, `->`, `=>`: ciało w kolejnych liniach o większym wcięciu jest pomijane.
    fn parse_func(&mut self, owner: usize) -> Result<Value, String> {
        if self.peek() == Some(b'(') {
            let mut depth = 0;
            while let Some(b) = self.peek() {
                self.pos += 1;
                match b {
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    b'\n' => return Err(self.err("parametry funkcji w kilku liniach")),
                    _ => {}
                }
            }
            self.skip_ws_inline();
        }
        if !(self.starts("->") || self.starts("=>")) {
            return Err(self.err("nawias bez `->` (wyrażenie nieobsługiwane)"));
        }
        self.pos += 2;
        if !self.at_line_end() {
            return Err(self.err("funkcja w jednej linii nieobsługiwana"));
        }
        self.skip_deeper_lines(owner);
        // Cofnij przed znak nowej linii, żeby wołający zobaczył koniec linii wartości.
        if self.pos > 0 && self.s[self.pos - 1] == b'\n' {
            self.pos -= 1;
        }
        Ok(Value::Func)
    }

    fn parse_number(&mut self) -> Result<Value, String> {
        let st = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
            self.skip_ws_inline();
        }
        let digits_start = self.pos;
        let mut frac = false;
        while let Some(b) = self.peek() {
            match b {
                b'0'..=b'9' => self.pos += 1,
                b'.' if !frac && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) => {
                    frac = true;
                    self.pos += 1;
                }
                b'e' | b'E' if self.pos > digits_start => {
                    frac = true;
                    self.pos += 1;
                    if matches!(self.peek(), Some(b'+' | b'-')) {
                        self.pos += 1;
                    }
                }
                _ => break,
            }
        }
        if self.pos == digits_start {
            self.pos = st;
            return Err(self.err("oczekiwano liczby"));
        }
        if self.peek().is_some_and(is_ident) {
            return Err(self.err("niepoprawna liczba"));
        }
        let raw: String = String::from_utf8_lossy(&self.s[st..self.pos])
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if frac {
            return Ok(Value::Num(raw));
        }
        raw.parse::<i64>()
            .map(Value::Int)
            .map_err(|_| self.err(format!("liczba poza zakresem: {raw}")))
    }

    fn parse_ident(&mut self) -> Result<Value, String> {
        let st = self.pos;
        if self.peek() == Some(b'@') {
            self.pos += 1;
        }
        loop {
            while self.peek().is_some_and(is_ident) {
                self.pos += 1;
            }
            if self.peek() == Some(b'.') && self.peek_at(1).is_some_and(is_ident_start) {
                self.pos += 1;
                continue;
            }
            break;
        }
        let word = String::from_utf8_lossy(&self.s[st..self.pos]).into_owned();
        self.skip_ws_inline();
        if matches!(self.peek(), Some(b'(')) {
            return Err(self.err(format!("wywołanie `{word}(…)` nieobsługiwane")));
        }
        Ok(match word.as_str() {
            "true" | "yes" | "on" => Value::Bool(true),
            "false" | "no" | "off" => Value::Bool(false),
            "null" | "undefined" => Value::Null,
            _ => Value::Ident(word),
        })
    }

    fn parse_string(&mut self) -> Result<String, String> {
        let q = self.peek().unwrap_or(b'"');
        let triple = self.peek_at(1) == Some(q) && self.peek_at(2) == Some(q);
        let start = self.pos;
        self.pos += if triple { 3 } else { 1 };
        let mut buf: Vec<u8> = Vec::new();
        loop {
            let Some(b) = self.peek() else {
                self.pos = start;
                return Err(self.err("niezamknięty napis"));
            };
            if b == q {
                if !triple {
                    self.pos += 1;
                    break;
                }
                if self.peek_at(1) == Some(q) && self.peek_at(2) == Some(q) {
                    self.pos += 3;
                    break;
                }
            }
            if b == b'\\' {
                self.pos += 1;
                let Some(e) = self.peek() else {
                    continue;
                };
                self.pos += 1;
                match e {
                    b'n' => buf.push(b'\n'),
                    b't' => buf.push(b'\t'),
                    b'r' => buf.push(b'\r'),
                    b'b' | b'f' | b'0' => {}
                    b'\n' => {
                        while matches!(self.peek(), Some(b' ' | b'\t')) {
                            self.pos += 1;
                        }
                    }
                    b'u' => {
                        let hex = self.s.get(self.pos..self.pos + 4).unwrap_or(b"");
                        let c = std::str::from_utf8(hex)
                            .ok()
                            .and_then(|h| u32::from_str_radix(h, 16).ok())
                            .and_then(char::from_u32);
                        match c {
                            Some(c) => {
                                self.pos += 4;
                                let mut tmp = [0u8; 4];
                                buf.extend_from_slice(c.encode_utf8(&mut tmp).as_bytes());
                            }
                            None => return Err(self.err("niepoprawna sekwencja \\u")),
                        }
                    }
                    other => buf.push(other),
                }
                continue;
            }
            buf.push(b);
            self.pos += 1;
        }
        let s = String::from_utf8(buf).map_err(|_| self.err("napis nie jest UTF-8"))?;
        Ok(if triple {
            dedent_block(&s)
        } else {
            fold_lines(&s)
        })
    }
}

/// Napis w jednej parze cudzysłowów, rozpisany na kilka linii: linie łączone spacją.
fn fold_lines(s: &str) -> String {
    if !s.contains('\n') {
        return s.to_string();
    }
    s.split('\n')
        .enumerate()
        .map(|(i, l)| if i == 0 { l.trim_end() } else { l.trim() })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Napis blokowy `"""`: bez pierwszej/ostatniej pustej linii i wspólnego wcięcia.
fn dedent_block(s: &str) -> String {
    if !s.contains('\n') {
        return s.to_string();
    }
    let mut lines: Vec<&str> = s.split('\n').collect();
    if lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    if lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let ind = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|l| l.get(ind..).unwrap_or("").trim_end_matches('\r'))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(text: &str) -> Value {
        let p = parse_value_str(text);
        assert!(p.errors.is_empty(), "błędy: {:?}", p.errors);
        p.value
    }

    #[test]
    fn implicit_object_with_arrays_and_nesting() {
        let v = ok(
            "ships:\n    \"X-wing\":\n        name: \"X-wing\"\n        attack: 3\n        actions: [\n            \"Focus\"\n            \"R-> Barrel Roll\"\n        ]\n        maneuvers: [\n            [ 0, 1, 2 ]\n            [ 3, 0, 0 ]\n        ]\nother: true\n",
        );
        let ship = v.get("ships").unwrap().get("X-wing").unwrap();
        assert_eq!(ship.get("attack").unwrap().as_i64(), Some(3));
        assert_eq!(
            ship.get("actions").unwrap().str_list(),
            ["Focus", "R-> Barrel Roll"]
        );
        let m = ship.get("maneuvers").unwrap().as_array().unwrap();
        assert_eq!(
            m[1],
            Value::Array(vec![Value::Int(3), Value::Int(0), Value::Int(0)])
        );
        assert_eq!(v.get("other"), Some(&Value::Bool(true)));
    }

    #[test]
    fn braced_entries_functions_and_idents_are_skipped_safely() {
        let text = "list: [\n    {\n        name: '\"Chopper\" (Astromech)'\n        id: 0\n        modifier_func: (stats) ->\n            if stats.x?\n                stats.x++ # } ] nie zamyka niczego\n        confersAddons: [\n            {\n                type: exportObj.Upgrade\n                slot: \"Crew\"\n            }\n        ]\n        ship_override:\n            actions: [\n                \"Focus\"\n            ]\n    }\n    {\n        name: \"B\", id: 1\n        restrictions: [\n            [\"Base\", \"Small\"]\n        ]\n    }\n]\n";
        let v = ok(text);
        let list = v.get("list").unwrap().as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(
            list[0].get("name").unwrap().as_str(),
            Some("\"Chopper\" (Astromech)")
        );
        assert_eq!(list[0].get("modifier_func"), Some(&Value::Func));
        let ca = list[0].get("confersAddons").unwrap().as_array().unwrap();
        assert_eq!(
            ca[0].get("type"),
            Some(&Value::Ident("exportObj.Upgrade".into()))
        );
        assert_eq!(
            list[0]
                .get("ship_override")
                .unwrap()
                .get("actions")
                .unwrap()
                .str_list(),
            ["Focus"]
        );
        assert_eq!(list[1].get("id").unwrap().as_i64(), Some(1));
        let r = list[1].get("restrictions").unwrap().as_array().unwrap();
        assert_eq!(r[0].str_list(), ["Base", "Small"]);
    }

    #[test]
    fn strings_numbers_comments() {
        let v = ok(
            "a: \"\"\"Tekst z \"cudzysłowem\" i %FORCE%\"\"\"\nb: \"\"\"\"\"\"\nc: -1 # komentarz\nd: 'x\\'y'\ne: 1.5\n###\nblok: komentarza\n###\nf: \"\\u00e9\"\n",
        );
        assert_eq!(
            v.get("a").unwrap().as_str(),
            Some("Tekst z \"cudzysłowem\" i %FORCE%")
        );
        assert_eq!(v.get("b").unwrap().as_str(), Some(""));
        assert_eq!(v.get("c").unwrap().as_i64(), Some(-1));
        assert_eq!(v.get("d").unwrap().as_str(), Some("x'y"));
        assert_eq!(v.get("e"), Some(&Value::Num("1.5".into())));
        assert_eq!(v.get("f").unwrap().as_str(), Some("é"));
        assert!(v.get("blok").is_none());
    }

    #[test]
    fn canonicalize_method_and_separator_errors() {
        let v = ok(
            "a: 'Guarded'.canonicalize()\nb: ['''You'd Better'''.canonicalize(),'X Y'.canonicalize()]\n",
        );
        assert_eq!(v.get("a").unwrap().as_str(), Some("guarded"));
        assert_eq!(v.get("b").unwrap().str_list(), ["youdbetter", "xy"]);
        let p = parse_value_str(
            "list: [\n    {\n        a: [1 2, 3]\n        b: 'x'.upper()\n        c: 4\n    }\n]\n",
        );
        assert_eq!(p.errors.len(), 2, "{:?}", p.errors);
        let o = &p.value.get("list").unwrap().as_array().unwrap()[0];
        assert_eq!(o.get("a").unwrap().as_array().unwrap().len(), 2);
        assert_eq!(o.get("c").unwrap().as_i64(), Some(4));
    }

    #[test]
    fn deep_nesting_is_an_error_not_a_crash() {
        let text = format!("a: {}{}\n", "[".repeat(5000), "]".repeat(5000));
        let p = parse_value_str(&text);
        assert!(!p.errors.is_empty());
        // Ucięty tekst w każdym miejscu: wynik albo błędy, nigdy panika.
        let src = "list: [\n    {\n        name: \"A\"\n        f: (s) ->\n            s++\n        t: '''x'''.canonicalize()\n    }\n]\n";
        for i in 0..src.len() {
            if src.is_char_boundary(i) {
                let _ = parse_value_str(&src[..i]);
            }
        }
    }

    #[test]
    fn duplicate_key_last_wins() {
        let v = ok("\"A\":\n    text: \"\"\"1\"\"\"\n\"A\":\n    text: \"\"\"2\"\"\"\n");
        assert_eq!(v.get("A").unwrap().get("text").unwrap().as_str(), Some("2"));
    }

    #[test]
    fn errors_are_reported_and_parsing_recovers() {
        let p = parse_value_str(
            "list: [\n    {\n        name: \"A\"\n        id: foo(1)\n    }\n    {\n        name: \"B\"\n    }\n]\n",
        );
        assert_eq!(p.errors.len(), 1, "{:?}", p.errors);
        assert!(p.errors[0].starts_with("<tekst>:4:"), "{}", p.errors[0]);
        let list = p.value.get("list").unwrap().as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].get("name").unwrap().as_str(), Some("B"));
    }

    #[test]
    fn parse_block_finds_header() {
        let text = "x = 1\nexportObj.basicCardData = ->\n    ships:\n        \"S\":\n            name: \"S\"\n    pilotsById: [\n    ]\nexportObj.other = ->\n    foo()\n";
        let p = parse_block(text, "f.coffee", "exportObj.basicCardData = ->").unwrap();
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        assert!(p.value.get("ships").unwrap().get("S").is_some());
        assert_eq!(
            p.value.get("pilotsById").unwrap().as_array().unwrap().len(),
            0
        );
        assert!(parse_block(text, "f.coffee", "brak =").is_err());
    }
}
