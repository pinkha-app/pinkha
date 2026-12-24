//! Formulas, written in TeX: what a formula can hold between its dollars, and
//! how it is said aloud.

/// A formula as it stands between two `$`, or `None` when it cannot: blank, a
/// `$` inside, a backslash that would take the closing one.
pub fn inline_formula(tex: &str) -> Option<String> {
    let one_line = tex.replace(['\n', '\r', '\t'], " ");
    let formula = one_line.trim_matches(char::is_whitespace);
    let mut chars = formula.chars();
    while let Some(c) = chars.next() {
        match c {
            '$' => return None,
            '\\' => {
                chars.next()?;
            }
            _ => {}
        }
    }
    (!formula.is_empty()).then(|| formula.to_string())
}

/// A formula as it was written by hand, ready to be kept: without the dollars
/// put around it, which are the file's. One left inside is the sign itself.
pub fn from_typed(source: &str) -> String {
    let mut tex = source.trim();
    for fence in ["$$", "$"] {
        let inside = tex.strip_prefix(fence).and_then(|t| t.strip_suffix(fence));
        if let Some(inside) = inside.filter(|t| !t.ends_with('\\')) {
            tex = inside.trim();
            break;
        }
    }
    let mut out = String::with_capacity(tex.len());
    let mut chars = tex.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                out.push(c);
                out.extend(chars.next());
            }
            '$' => out.push_str("\\$"),
            _ => out.push(c),
        }
    }
    out
}

/// Where `$$` first stands in `text`, not after a backslash.
pub fn block_fence(text: &str) -> Option<usize> {
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '$' if matches!(chars.peek(), Some((_, '$'))) => return Some(at),
            _ => {}
        }
    }
    None
}

/// The source of a block without the `$$` that would end it. TeX reads a
/// lone `$` there as an error, two of them no better.
pub fn block_source(tex: &str) -> String {
    let mut lines = Vec::new();
    for line in tex.split('\n') {
        let mut line = line.to_string();
        while let Some(at) = block_fence(&line) {
            line.insert(at + 1, ' ');
        }
        lines.push(line);
    }
    lines.join("\n")
}

/// `\|` under its other name: in a cell of a table, a backslash before a bar
/// is the table's.
pub fn without_escaped_bars(tex: &str) -> String {
    let mut out = String::with_capacity(tex.len());
    let mut chars = tex.chars();
    while let Some(c) = chars.next() {
        match (c, c == '\\') {
            (_, true) => match chars.next() {
                Some('|') => out.push_str("\\Vert "),
                next => {
                    out.push(c);
                    out.extend(next);
                }
            },
            _ => out.push(c),
        }
    }
    out.trim_end().to_string()
}

/// A formula in the label of a link, where a lone bracket, a `<` or a
/// backtick would hide the end of the label: under their other names.
pub fn in_a_label(tex: &str) -> String {
    let mut depth = 0i32;
    let mut is_balanced = true;
    let mut escaped = false;
    for c in tex.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                is_balanced &= depth >= 0;
            }
            _ => {}
        }
    }
    is_balanced &= depth == 0;
    let mut out = String::with_capacity(tex.len());
    let mut chars = tex.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                out.push(c);
                out.extend(chars.next());
            }
            '<' => out.push_str("\\lt "),
            '`' => out.push_str("\\lq "),
            '[' if !is_balanced => out.push_str("\\lbrack "),
            ']' if !is_balanced => out.push_str("\\rbrack "),
            _ => out.push(c),
        }
    }
    out.trim_end().to_string()
}

/// The language a formula is said in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speech {
    English,
    French,
}

const DEEPEST: usize = 64;

/// Whether everything that reads formulas may be given this one. Each does it
/// by calling itself for every group, and a file could hold thousands of them
/// one in the other: enough to run out of stack.
pub fn is_readable(tex: &str) -> bool {
    let mut groups: Vec<usize> = Vec::new();
    let mut depth = 0usize;
    // Commands still to be given what they apply to.
    let mut waiting = 0usize;
    for token in tokens(tex) {
        match token {
            Token::Char('{') => {
                groups.push(1 + waiting);
                depth += 1 + waiting;
                waiting = 0;
            }
            Token::Char('}') => {
                depth -= groups.pop().unwrap_or_default();
                waiting = 0;
            }
            Token::Command(_) | Token::Char('^' | '_' | '[' | '(') => waiting += 1,
            _ => waiting = 0,
        }
        if depth + waiting > DEEPEST {
            return false;
        }
    }
    true
}

/// A formula in words, for VoiceOver. What it does not know is said by its
/// name: a formula is never silent.
pub fn spoken(tex: &str, language: Speech) -> String {
    if !is_readable(tex) {
        return tex.to_string();
    }
    let mut speaker = Speaker {
        tokens: tokens(tex),
        at: 0,
        language,
    };
    let words = speaker.until(&[]);
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Command(String),
    Number(String),
    Char(char),
    /// What `\text{…}` holds.
    Words(String),
}

fn tokens(tex: &str) -> Vec<Token> {
    let chars: Vec<char> = tex.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let run = |from: usize, belongs: fn(&char) -> bool| {
            from + chars[from..].iter().take_while(|c| belongs(c)).count()
        };
        if c == '\\' {
            let end = run(i + 1, char::is_ascii_alphabetic);
            if end == i + 1 {
                out.extend(chars.get(end).map(|c| Token::Command(c.to_string())));
                i = end + 1;
                continue;
            }
            let name: String = chars[i + 1..end].iter().collect();
            i = end;
            let holds_words = name.starts_with("text") || name == "mbox" || name == "operatorname";
            if holds_words
                && chars.get(i) == Some(&'{')
                && let Some(length) = chars[i..].iter().position(|c| *c == '}')
            {
                out.push(Token::Words(chars[i + 1..i + length].iter().collect()));
                i += length + 1;
            } else {
                out.push(Token::Command(name));
            }
        } else if c.is_ascii_digit() {
            let mut end = run(i, char::is_ascii_digit);
            if matches!(chars.get(end), Some('.' | ','))
                && chars.get(end + 1).is_some_and(char::is_ascii_digit)
            {
                end = run(end + 1, char::is_ascii_digit);
            }
            out.push(Token::Number(chars[i..end].iter().collect()));
            i = end;
        } else {
            if !c.is_whitespace() {
                out.push(Token::Char(c));
            }
            i += 1;
        }
    }
    out
}

struct Speaker {
    tokens: Vec<Token>,
    at: usize,
    language: Speech,
}

impl Speaker {
    fn say(&self, english: &str, french: &str) -> String {
        match self.language {
            Speech::English => format!(" {english} "),
            Speech::French => format!(" {french} "),
        }
    }

    fn peek_is(&self, token: &Token) -> bool {
        self.tokens.get(self.at) == Some(token)
    }

    fn take(&mut self, token: &Token) -> bool {
        let found = self.peek_is(token);
        self.at += usize::from(found);
        found
    }

    fn until(&mut self, ends: &[Token]) -> String {
        let mut out = String::new();
        while let Some(token) = self.tokens.get(self.at).cloned() {
            self.at += 1;
            if ends.contains(&token) {
                break;
            }
            out.push_str(&self.token(token));
        }
        out
    }

    /// `{…}`, or the one token that stands for it.
    fn argument(&mut self) -> String {
        if self.take(&Token::Char('{')) {
            return self.until(&[Token::Char('}')]);
        }
        let Some(token) = self.tokens.get(self.at).cloned() else {
            return String::new();
        };
        self.at += 1;
        self.token(token)
    }

    fn is_short(words: &str) -> bool {
        words.split_whitespace().count() < 2
    }

    fn token(&mut self, token: Token) -> String {
        match token {
            Token::Number(digits) => format!(" {digits} "),
            Token::Words(words) => format!(" {words} "),
            Token::Char(c) => self.character(c),
            Token::Command(name) => self.command(&name),
        }
    }

    fn character(&mut self, c: char) -> String {
        match c {
            '{' => self.until(&[Token::Char('}')]),
            '}' | '~' => String::new(),
            '&' => self.say(",", ","),
            '^' => self.power(),
            '_' => {
                let index = self.argument();
                self.say("sub", "indice") + &index
            }
            '+' => self.say("plus", "plus"),
            '-' | '−' => self.say("minus", "moins"),
            '=' => self.say("equals", "égale"),
            '<' => self.say("less than", "inférieur à"),
            '>' => self.say("greater than", "supérieur à"),
            '*' => self.say("times", "fois"),
            '/' => self.say("over", "sur"),
            '!' => self.say("factorial", "factorielle"),
            '\'' => self.say("prime", "prime"),
            '(' => self.say("open parenthesis", "parenthèse ouvrante"),
            ')' => self.say("close parenthesis", "parenthèse fermante"),
            '[' => self.say("open bracket", "crochet ouvrant"),
            ']' => self.say("close bracket", "crochet fermant"),
            '|' => self.say("bar", "barre"),
            _ => format!(" {c} "),
        }
    }

    fn power(&mut self) -> String {
        if self.take(&Token::Command("circ".into())) {
            return self.say("degrees", "degrés");
        }
        let exponent = self.argument();
        match exponent.trim() {
            "2" => self.say("squared", "au carré"),
            "3" => self.say("cubed", "au cube"),
            "prime" => exponent,
            _ if Self::is_short(&exponent) => self.say("to the power", "puissance") + &exponent,
            _ => {
                self.say("to the power", "puissance")
                    + &exponent
                    + &self.say("end power", "fin puissance")
            }
        }
    }

    fn fraction(&mut self) -> String {
        let (above, below) = (self.argument(), self.argument());
        if Self::is_short(&above) && Self::is_short(&below) {
            return above + &self.say("over", "sur") + &below;
        }
        self.say("fraction", "fraction")
            + &above
            + &self.say("over", "sur")
            + &below
            + &self.say("end fraction", "fin fraction")
    }

    fn root(&mut self) -> String {
        let degree = if self.take(&Token::Char('[')) {
            self.until(&[Token::Char(']')])
        } else {
            String::new()
        };
        let inside = self.argument();
        let opening = match degree.trim() {
            "" => self.say("square root of", "racine carrée de"),
            "3" => self.say("cube root of", "racine cubique de"),
            degree => self.say(&format!("root {degree} of"), &format!("racine {degree} de")),
        };
        let closing = if Self::is_short(&inside) {
            String::new()
        } else {
            self.say("end root", "fin racine")
        };
        opening + &inside + &closing
    }

    /// `\sum_{i=1}^{n}`, `\int_0^1`: from where to where, then of what.
    fn with_bounds(&mut self, name: String) -> String {
        let (mut from, mut to) = (None, None);
        loop {
            if self.take(&Token::Command("limits".into()))
                || self.take(&Token::Command("nolimits".into()))
            {
                continue;
            }
            if from.is_none() && self.take(&Token::Char('_')) {
                from = Some(self.argument());
            } else if to.is_none() && self.take(&Token::Char('^')) {
                to = Some(self.argument());
            } else {
                break;
            }
        }
        let is_bounded = from.is_some() || to.is_some();
        let mut out = name;
        if let Some(from) = from {
            let word = if to.is_some() {
                self.say("from", "de")
            } else {
                self.say("over", "sur")
            };
            out.push_str(&(word + &from));
        }
        if let Some(to) = to {
            out.push_str(&(self.say("to", "à") + &to));
        }
        out + &self.say(
            if is_bounded { ", of" } else { "of" },
            if is_bounded { ", de" } else { "de" },
        )
    }

    fn environment(&mut self) -> String {
        let name = self.raw_argument();
        match name.trim_end_matches('*') {
            "cases" => self.say("cases:", "cas :"),
            name if name.ends_with("matrix") => self.say("matrix:", "matrice :"),
            _ => String::new(),
        }
    }

    /// The letters of `{name}`, unsaid.
    fn raw_argument(&mut self) -> String {
        let mut name = String::new();
        if self.take(&Token::Char('{')) {
            while let Some(token) = self.tokens.get(self.at) {
                self.at += 1;
                match token {
                    Token::Char('}') => break,
                    Token::Char(c) => name.push(*c),
                    _ => {}
                }
            }
        }
        name
    }

    fn command(&mut self, name: &str) -> String {
        match name {
            "frac" | "dfrac" | "tfrac" | "cfrac" => return self.fraction(),
            "binom" | "dbinom" | "tbinom" => {
                let (n, k) = (self.argument(), self.argument());
                return k + &self.say("chosen from", "parmi") + &n;
            }
            "sqrt" => return self.root(),
            "sum" => return self.bounded("sum", "somme"),
            "prod" => return self.bounded("product", "produit"),
            "int" => return self.bounded("integral", "intégrale"),
            "iint" => return self.bounded("double integral", "intégrale double"),
            "iiint" => return self.bounded("triple integral", "intégrale triple"),
            "oint" => return self.bounded("contour integral", "intégrale de contour"),
            "lim" => return self.bounded("limit", "limite"),
            "bigcup" => return self.bounded("union", "union"),
            "bigcap" => return self.bounded("intersection", "intersection"),
            "begin" => return self.environment(),
            "end" => {
                self.raw_argument();
                return self.say(",", ",");
            }
            "color" | "textcolor" => {
                self.raw_argument();
                return String::new();
            }
            "vec" | "overrightarrow" => {
                return self.say("vector", "vecteur") + &self.argument();
            }
            "hat" | "widehat" => return self.argument() + &self.say("hat", "chapeau"),
            "bar" | "overline" => return self.argument() + &self.say("bar", "barre"),
            "tilde" | "widetilde" => return self.argument() + &self.say("tilde", "tilde"),
            "dot" => return self.argument() + &self.say("dot", "point"),
            "ddot" => return self.argument() + &self.say("double dot", "deux points"),
            "left" | "right" => {
                // `\left.` closes nothing that shows.
                self.take(&Token::Char('.'));
                return String::new();
            }
            _ => {}
        }
        if let Some((_, english, french)) = WORDS.iter().find(|(known, _, _)| *known == name) {
            return self.say(english, french);
        }
        if STYLES.contains(&name) {
            return String::new();
        }
        format!(" {name} ")
    }

    fn bounded(&mut self, english: &str, french: &str) -> String {
        let name = self.say(english, french);
        self.with_bounds(name)
    }
}

/// What changes the look and nothing to say.
const STYLES: [&str; 37] = [
    "mathrm",
    "mathbf",
    "mathit",
    "mathbb",
    "mathcal",
    "mathfrak",
    "mathsf",
    "mathtt",
    "mathscr",
    "boldsymbol",
    "bm",
    "rm",
    "bf",
    "it",
    "displaystyle",
    "textstyle",
    "scriptstyle",
    "scriptscriptstyle",
    "limits",
    "nolimits",
    "quad",
    "qquad",
    ",",
    ";",
    ":",
    "!",
    " ",
    "big",
    "Big",
    "bigg",
    "Bigg",
    "bigl",
    "bigr",
    "middle",
    "hline",
    "nonumber",
    "notag",
];

/// Commands said otherwise than by their name, which Greek letters are.
const WORDS: [(&str, &str, &str); 88] = [
    ("\\", ",", ","),
    ("|", "double bar", "double barre"),
    ("Vert", "double bar", "double barre"),
    ("vert", "bar", "barre"),
    ("{", "open brace", "accolade ouvrante"),
    ("}", "close brace", "accolade fermante"),
    ("%", "percent", "pour cent"),
    ("$", "dollar", "dollar"),
    ("&", "and", "et"),
    ("#", "number sign", "dièse"),
    ("_", "underscore", "tiret bas"),
    ("times", "times", "fois"),
    ("cdot", "times", "fois"),
    ("ast", "times", "fois"),
    ("div", "divided by", "divisé par"),
    ("pm", "plus or minus", "plus ou moins"),
    ("mp", "minus or plus", "moins ou plus"),
    ("le", "less than or equal to", "inférieur ou égal à"),
    ("leq", "less than or equal to", "inférieur ou égal à"),
    ("leqslant", "less than or equal to", "inférieur ou égal à"),
    ("ge", "greater than or equal to", "supérieur ou égal à"),
    ("geq", "greater than or equal to", "supérieur ou égal à"),
    (
        "geqslant",
        "greater than or equal to",
        "supérieur ou égal à",
    ),
    ("lt", "less than", "inférieur à"),
    ("gt", "greater than", "supérieur à"),
    ("ll", "much less than", "très inférieur à"),
    ("gg", "much greater than", "très supérieur à"),
    ("ne", "is not equal to", "différent de"),
    ("neq", "is not equal to", "différent de"),
    ("approx", "approximately equals", "environ égal à"),
    ("simeq", "approximately equals", "environ égal à"),
    ("sim", "similar to", "équivalent à"),
    ("equiv", "is equivalent to", "congru à"),
    ("propto", "proportional to", "proportionnel à"),
    ("infty", "infinity", "infini"),
    ("partial", "partial", "d rond"),
    ("nabla", "nabla", "nabla"),
    ("to", "to", "tend vers"),
    ("rightarrow", "to", "vers"),
    ("longrightarrow", "to", "vers"),
    ("leftarrow", "from", "depuis"),
    ("mapsto", "maps to", "donne"),
    ("Rightarrow", "implies", "implique"),
    ("implies", "implies", "implique"),
    ("Leftrightarrow", "if and only if", "si et seulement si"),
    ("iff", "if and only if", "si et seulement si"),
    ("in", "in", "appartient à"),
    ("notin", "not in", "n'appartient pas à"),
    ("ni", "contains", "contient"),
    ("subset", "subset of", "inclus dans"),
    ("subseteq", "subset of or equal to", "inclus ou égal à"),
    ("supset", "superset of", "contient"),
    ("cup", "union", "union"),
    ("cap", "intersection", "inter"),
    ("setminus", "minus", "privé de"),
    ("emptyset", "empty set", "ensemble vide"),
    ("varnothing", "empty set", "ensemble vide"),
    ("forall", "for all", "pour tout"),
    ("exists", "there exists", "il existe"),
    ("neg", "not", "non"),
    ("lnot", "not", "non"),
    ("land", "and", "et"),
    ("wedge", "and", "et"),
    ("lor", "or", "ou"),
    ("vee", "or", "ou"),
    ("ldots", "dots", "et ainsi de suite"),
    ("cdots", "dots", "et ainsi de suite"),
    ("dots", "dots", "et ainsi de suite"),
    ("vdots", "dots", "et ainsi de suite"),
    ("ddots", "dots", "et ainsi de suite"),
    ("circ", "composed with", "rond"),
    ("perp", "perpendicular to", "perpendiculaire à"),
    ("parallel", "parallel to", "parallèle à"),
    ("angle", "angle", "angle"),
    ("degree", "degrees", "degrés"),
    ("prime", "prime", "prime"),
    ("langle", "open angle bracket", "chevron ouvrant"),
    ("rangle", "close angle bracket", "chevron fermant"),
    ("lbrack", "open bracket", "crochet ouvrant"),
    ("rbrack", "close bracket", "crochet fermant"),
    ("lfloor", "floor of", "partie entière de"),
    ("rfloor", "end floor", "fin partie entière"),
    ("sin", "sine", "sinus"),
    ("cos", "cosine", "cosinus"),
    ("tan", "tangent", "tangente"),
    ("ln", "natural logarithm", "logarithme népérien"),
    ("log", "logarithm", "logarithme"),
    ("exp", "exponential", "exponentielle"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_too_deep_is_not_read() {
        assert!(is_readable(
            "\\sqrt{1 + \\frac{x^{2_i}}{\\left(a\\right)}} \\alpha\\beta\\gamma"
        ));
        assert!(is_readable(&"\\sqrt{a} + \\frac{1}{x^{2}} ".repeat(1_000)));
        for piece in ["{", "\\sqrt", "x^{", "\\sqrt[", "\\left("] {
            let deep = piece.repeat(20_000);
            assert!(!is_readable(&deep), "{piece}");
            assert_eq!(spoken(&deep, Speech::English), deep);
        }
    }

    #[test]
    fn the_dollars_typed_around_a_formula_are_not_in_it() {
        for (typed, kept) in [
            (" $x^2$ ", "x^2"),
            ("$$\nx\n$$", "x"),
            ("x + 1", "x + 1"),
            ("5$ + \\$", "5\\$ + \\$"),
            ("$", "\\$"),
            ("", ""),
        ] {
            assert_eq!(from_typed(typed), kept, "{typed}");
        }
    }

    #[test]
    fn a_formula_stands_between_dollars_or_is_text() {
        assert_eq!(inline_formula(" x^2\n+ 1 ").as_deref(), Some("x^2 + 1"));
        assert_eq!(inline_formula("5\\$").as_deref(), Some("5\\$"));
        assert_eq!(inline_formula("a\\\\").as_deref(), Some("a\\\\"));
        for tex in ["", "  ", "a$b", "a\\", "a\\\\\\ "] {
            assert_eq!(inline_formula(tex), None, "{tex:?}");
        }
    }

    #[test]
    fn a_block_never_holds_its_own_end() {
        assert_eq!(block_fence("a\\$$ b$$"), Some(6));
        assert_eq!(block_source("a$$$b\n\\$$"), "a$ $ $b\n\\$$");
    }

    #[test]
    fn other_names_for_what_markdown_would_take() {
        assert_eq!(
            without_escaped_bars("\\|x\\| | \\\\|"),
            "\\Vert x\\Vert  | \\\\|"
        );
        assert_eq!(in_a_label("\\sqrt[3]{x}"), "\\sqrt[3]{x}");
        assert_eq!(in_a_label("]0,1["), "\\rbrack 0,1\\lbrack");
        assert_eq!(in_a_label("a<b"), "a\\lt b");
    }

    #[test]
    fn formulas_are_said_in_words() {
        for (tex, english, french) in [
            (
                "e^{i\\pi} + 1 = 0",
                "e to the power i pi end power plus 1 equals 0",
                "e puissance i pi fin puissance plus 1 égale 0",
            ),
            (
                "x^2 \\le 9",
                "x squared less than or equal to 9",
                "x au carré inférieur ou égal à 9",
            ),
            ("\\frac{1}{2}", "1 over 2", "1 sur 2"),
            (
                "\\frac{a+b}{2}",
                "fraction a plus b over 2 end fraction",
                "fraction a plus b sur 2 fin fraction",
            ),
            ("\\sqrt{2}", "square root of 2", "racine carrée de 2"),
            (
                "\\sum_{i=1}^{n} i",
                "sum from i equals 1 to n , of i",
                "somme de i égale 1 à n , de i",
            ),
            ("\\mathbb{R}", "R", "R"),
            ("\\text{si } x_1", "si x sub 1", "si x indice 1"),
            ("\\unknown", "unknown", "unknown"),
        ] {
            assert_eq!(spoken(tex, Speech::English), english);
            assert_eq!(spoken(tex, Speech::French), french);
        }
    }
}
