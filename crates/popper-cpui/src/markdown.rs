use crate::{platform, theme};
use cpui::{IconName, Ui};
use pulldown_cmark::{CodeBlockKind, Event as E, Options, Parser, Tag as T, TagEnd};
use std::time::{Duration, Instant};

fn symbol(name: &str) -> Option<char> {
    let greek = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega";
    if let Some(i) = greek
        .split_whitespace()
        .position(|n| n.eq_ignore_ascii_case(name))
    {
        return if name.starts_with(char::is_uppercase) {
            "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩ"
        } else {
            "αβγδεζηθικλμνξοπρστυφχψω"
        }
        .chars()
        .nth(i);
    }
    "varepsilonϵ varthetaϑ varphiϕ varrhoϱ varsigmaς varpiϖ varkappaϰ times× div÷ pm± mp∓ cdot· ast∗ circ∘ bullet• oplus⊕ otimes⊗ le≤ leq≤ ge≥ geq≥ ne≠ neq≠ approx≈ sim∼ simeq≃ cong≅ equiv≡ propto∝ ll≪ gg≫ to→ gets← rightarrow→ leftarrow← leftrightarrow↔ Rightarrow⇒ Leftarrow⇐ Leftrightarrow⇔ implies⇒ iff⇔ mapsto↦ uparrow↑ downarrow↓ longrightarrow⟶ in∈ notin∉ ni∋ subset⊂ subseteq⊆ supset⊃ supseteq⊇ cup∪ cap∩ bigcup⋃ bigcap⋂ emptyset∅ varnothing∅ setminus∖ forall∀ exists∃ nexists∄ neg¬ land∧ lor∨ wedge∧ vee∨ int∫ iint∬ iiint∭ oint∮ sum∑ prod∏ coprod∐ sqrt√ infty∞ partial∂ nabla∇ angle∠ perp⊥ parallel∥ degree° ldots… dots… cdots⋯ vdots⋮ ddots⋱ therefore∴ because∵ ellℓ hbarℏ prime′".split_whitespace().find_map(|v|v.strip_prefix(name).filter(|s|s.chars().count()==1)?.chars().next())
}

fn parse(input: &mut &str, depth: u8, one: bool) -> String {
    if depth > 48 {
        return String::new();
    }
    let mut out = String::new();
    while let Some(c) = input.chars().next() {
        *input = &input[c.len_utf8()..];
        match c {
            '}' if depth > 0 => break,
            '{' => out += &parse(input, depth + 1, false),
            '^' | '_' => {
                let arg = parse(input, depth + 1, true);
                let map = if c == '^' {
                    "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿⁱ"
                } else {
                    "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₙᵢ"
                };
                let converted: Option<String> = arg
                    .chars()
                    .map(|a| map.chars().nth("0123456789+-=()ni".find(a)?))
                    .collect();
                if let Some(x) = converted {
                    out += &x
                } else {
                    out.push(c);
                    out += &arg
                }
            }
            '\\' => {
                let n = input.bytes().take_while(u8::is_ascii_alphabetic).count();
                let cmd = &input[..n];
                *input = &input[n..];
                match cmd {
                    "frac" | "dfrac" | "tfrac" => {
                        *input = input.trim_start();
                        let a = parse(input, depth + 1, true);
                        *input = input.trim_start();
                        let b = parse(input, depth + 1, true);
                        out += &format!("({a})/({b})")
                    }
                    "sqrt" if input.trim_start().starts_with('{') => {
                        *input = input.trim_start();
                        let arg = parse(input, depth + 1, true);
                        if arg.chars().count() == 1 {
                            out.push('√');
                            out += &arg
                        } else {
                            out += &format!("√({arg})")
                        }
                    }
                    "left" | "right" | "mathrm" | "text" | "mathbf" | "mathbb" => {}
                    "quad" | "qquad" => out.push(' '),
                    "" => {
                        if let Some(x) = input.chars().next() {
                            out.push(if ",;:".contains(x) { ' ' } else { x });
                            *input = &input[x.len_utf8()..]
                        }
                    }
                    _ => {
                        if let Some(x) = symbol(cmd) {
                            out.push(x)
                        } else if ["sin", "cos", "tan", "log", "ln", "lim", "max", "min", "exp"]
                            .contains(&cmd)
                        {
                            out += cmd
                        } else {
                            out.push('\\');
                            out += cmd
                        }
                    }
                }
            }
            _ => out.push(c),
        }
        if one {
            break;
        }
    }
    out
}
pub fn format_math_unicode(mut input: &str) -> String {
    parse(&mut input, 0, false)
}
fn plain(events: &[E]) -> String {
    events
        .iter()
        .map(|e| match e {
            E::Text(x)
            | E::Code(x)
            | E::Html(x)
            | E::InlineHtml(x)
            | E::InlineMath(x)
            | E::DisplayMath(x) => x.as_ref(),
            E::SoftBreak | E::HardBreak => "\n",
            _ => "",
        })
        .collect()
}
fn end(events: &[E]) -> usize {
    let mut depth = 0;
    for (i, e) in events.iter().enumerate() {
        match e {
            E::Start(_) => depth += 1,
            E::End(_) => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    events.len()
}
fn inline(ui: &mut Ui<'_>, events: &[E], size: i32) {
    if events.is_empty() {
        return;
    }
    let click = ui
        .rich_text(|t| {
            let (mut bold, mut italic, mut strike) = (0usize, 0usize, 0usize);
            let mut link = None;
            let mut skip = 0;
            for (i, e) in events.iter().enumerate() {
                if i < skip {
                    continue;
                }
                let text = match e {
                    E::Start(T::Strong) => {
                        bold += 1;
                        continue;
                    }
                    E::End(TagEnd::Strong) => {
                        bold = bold.saturating_sub(1);
                        continue;
                    }
                    E::Start(T::Emphasis) => {
                        italic += 1;
                        continue;
                    }
                    E::End(TagEnd::Emphasis) => {
                        italic = italic.saturating_sub(1);
                        continue;
                    }
                    E::Start(T::Strikethrough) => {
                        strike += 1;
                        continue;
                    }
                    E::End(TagEnd::Strikethrough) => {
                        strike = strike.saturating_sub(1);
                        continue;
                    }
                    E::Start(T::Link { dest_url, .. }) => {
                        let lower = dest_url.to_ascii_lowercase();
                        link = (lower.starts_with("https://") || lower.starts_with("http://"))
                            .then(|| dest_url.to_string());
                        continue;
                    }
                    E::End(TagEnd::Link) => {
                        link = None;
                        continue;
                    }
                    E::Start(T::Image { .. }) => {
                        skip = i + end(&events[i..]) + 1;
                        format!("[图片: {}]", plain(&events[i + 1..skip - 1]))
                    }
                    E::TaskListMarker(done) => if *done { "☑ " } else { "☐ " }.into(),
                    E::InlineMath(x) | E::DisplayMath(x) => format_math_unicode(x),
                    E::SoftBreak
                    | E::HardBreak
                    | E::Text(_)
                    | E::Html(_)
                    | E::InlineHtml(_)
                    | E::Code(_) => plain(std::slice::from_ref(e)),
                    _ => continue,
                };
                let mut run = if let Some(key) = &link {
                    t.link(text, key.clone())
                } else if matches!(e, E::Code(_) | E::InlineMath(_)) {
                    t.code(text)
                } else {
                    t.text(text)
                };
                if bold > 0 || size > 0 {
                    run = run.font_bold()
                }
                if italic > 0 || matches!(e, E::InlineMath(_)) {
                    run = run.italic()
                }
                if strike > 0 {
                    run = run.line_through()
                }
            }
        })
        .selectable()
        .w_fill()
        .clicked_key();
    if let Some(url) = click {
        let _ = platform::open_external_url(&url);
    }
}
fn blocks(
    ui: &mut Ui<'_>,
    mut events: &[E],
    mut number: Option<u64>,
    header: bool,
    depth: u8,
    code_index: &mut usize,
) {
    if depth > 32 {
        ui.text(plain(events)).selectable();
        return;
    }
    let p = theme::palette(ui);
    let border_strong = ui.theme().border_strong;
    while !events.is_empty() {
        let is_block = |e: &E| {
            matches!(
                e,
                E::Rule
                    | E::DisplayMath(_)
                    | E::Start(
                        T::Paragraph
                            | T::Heading { .. }
                            | T::BlockQuote(_)
                            | T::CodeBlock(_)
                            | T::List(_)
                            | T::Item
                            | T::Table(_)
                            | T::TableHead
                            | T::TableRow
                            | T::TableCell
                    )
            )
        };
        if !is_block(&events[0]) {
            // Keep paired inline tags together even when their label contains display math.
            let mut n = 0;
            while n < events.len() && !is_block(&events[n]) {
                n += if matches!(events[n], E::Start(_)) {
                    end(&events[n..]) + 1
                } else {
                    1
                };
            }
            inline(ui, &events[..n], header as i32);
            events = &events[n..];
            continue;
        }
        let first = &events[0];
        let n = if matches!(first, E::Start(_)) {
            end(events)
        } else {
            0
        };
        let inner = &events[1..n.max(1)];
        events = &events[n + 1..];
        let mut render = |ui: &mut Ui<'_>| blocks(ui, inner, None, header, depth + 1, code_index);
        match first {
            E::Rule => ui.separator(),
            E::DisplayMath(x) => {
                ui.row()
                    .w_fill()
                    .p(10)
                    .rounded_md()
                    .gap(8)
                    .bg(p.code_bg)
                    .children(|ui| {
                        ui.column().w(3).h_fill().bg(border_strong).children(|_| {});
                        ui.text(format_math_unicode(x)).selectable().w_fill();
                    });
            }
            E::Start(T::Heading { level, .. }) => {
                let size = [20, 18, 16, 15, 14, 13][*level as usize - 1];
                ui.column()
                    .w_fill()
                    .pt(6)
                    .pb(2)
                    .text_size(size)
                    .children(|ui| inline(ui, inner, size));
            }
            E::Start(T::CodeBlock(kind)) => {
                let copy_key = ("code-copy", *code_index);
                *code_index += 1;
                ui.column()
                    .w_fill()
                    .bordered()
                    .bg(p.code_bg)
                    .rounded_md()
                    .overflow_hidden()
                    .gap(0)
                    .children(|ui| {
                        let code = plain(inner);
                        ui.row()
                            .w_fill()
                            .bg(p.code_header_bg)
                            .px(10)
                            .py(4)
                            .children(|ui| {
                                let lang = match kind {
                                    CodeBlockKind::Fenced(lang) => {
                                        lang.split_whitespace().next().unwrap_or("")
                                    }
                                    _ => "",
                                };
                                if !lang.is_empty() {
                                    ui.text(lang).text_sm().muted().mono();
                                }
                                ui.spacer();
                                let copied = ui
                                    .local(&copy_key, || None::<Instant>)
                                    .is_some_and(|end| end > Instant::now());
                                let (icon, label) = if copied {
                                    (IconName::Check, "已复制")
                                } else {
                                    (IconName::Copy, "复制")
                                };
                                if ui.button(label).icon(icon).small().ghost().w(76).clicked()
                                    && platform::copy_to_clipboard(Some(ui), &code).is_ok()
                                {
                                    let delay = Duration::from_millis(1400);
                                    ui.local_mut(
                                        &copy_key,
                                        || None,
                                        |end| *end = Some(Instant::now() + delay),
                                    );
                                    ui.request_repaint();
                                    ui.request_repaint_after(delay);
                                }
                            });
                        ui.column().w_fill().p(10).children(|ui| {
                            ui.text(code.trim_end_matches('\n'))
                                .mono()
                                .selectable()
                                .w_fill();
                        });
                    });
            }
            E::Start(T::BlockQuote(_)) => {
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.column()
                        .w(3)
                        .h_fill()
                        .bg(p.accent_border)
                        .children(|_| {});
                    ui.column().w_fill().muted().gap(4).children(render);
                });
            }
            E::Start(T::List(start)) => blocks(ui, inner, *start, header, depth + 1, code_index),
            E::Start(T::Item) => {
                ui.row().w_fill().gap(5).children(|ui| {
                    if let Some(i) = &mut number {
                        ui.text(format!("{i}.")).tabular_nums(true);
                        *i = i.saturating_add(1)
                    } else if !matches!(inner.first(), Some(E::TaskListMarker(_))) {
                        ui.text("•");
                    }
                    ui.column().w_fill().gap(4).children(render);
                });
            }
            E::Start(T::TableHead | T::TableRow) => {
                ui.column().w_fill().gap(0).children(|ui| {
                    ui.row()
                        .w_fill()
                        .when(matches!(first, E::Start(T::TableHead)), |r| {
                            r.bg(p.header_bg)
                        })
                        .gap(0)
                        .children(|ui| {
                            blocks(
                                ui,
                                inner,
                                None,
                                matches!(first, E::Start(T::TableHead)),
                                depth + 1,
                                code_index,
                            )
                        });
                    ui.separator();
                });
            }
            E::Start(T::TableCell) => {
                ui.column().w_fill().px(10).py(6).children(render);
            }
            _ => render(ui),
        }
    }
}
pub fn render_markdown(ui: &mut Ui<'_>, source: &str) {
    if source.chars().count() > 16384 {
        ui.text(source).w_fill().selectable();
        return;
    }
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH;
    let events = Parser::new_ext(source, opts).collect::<Vec<_>>();
    let mut code_index = 0;
    blocks(ui, &events, None, false, 0, &mut code_index)
}
