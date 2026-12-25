// SPDX-License-Identifier: GPL-3.0-or-later

//! Notas das releases, de Markdown para blocos que a interface sabe mostrar.

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

/// Trecho de texto com a mesma formatação.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    /// Sempre `https`.
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading(Vec<Span>),
    Paragraph(Vec<Span>),
    /// Item de lista. `depth` começa em zero; `number` só existe em listas numeradas.
    Item {
        depth: usize,
        number: Option<u64>,
        text: Vec<Span>,
    },
    Code(String),
}

impl Block {
    fn spans(&self) -> &[Span] {
        match self {
            Self::Heading(text) | Self::Paragraph(text) | Self::Item { text, .. } => text,
            Self::Code(_) => &[],
        }
    }
}

/// Lê o Markdown. HTML é descartado, e links que não são `https` viram texto.
pub fn parse(markdown: &str) -> Vec<Block> {
    let mut reader = Reader::default();
    for event in Parser::new(markdown) {
        reader.read(event);
    }
    reader.flush();
    reader.blocks
}

/// Como `parse`, sem o título que repete a versão no início das notas.
pub(crate) fn parse_release(markdown: &str, version: &str) -> Vec<Block> {
    let mut blocks = parse(markdown);
    let repeated = blocks.first().is_some_and(|block| {
        let title: String = block.spans().iter().map(|span| &*span.text).collect();
        matches!(block, Block::Heading(_))
            && title
                .split_whitespace()
                .any(|word| word.trim_start_matches('v') == version)
    });
    if repeated {
        blocks.remove(0);
    }
    blocks
}

#[derive(Default)]
struct Reader {
    blocks: Vec<Block>,
    text: Vec<Span>,
    style: Span,
    heading: bool,
    code: Option<String>,
    /// Próximo número de cada lista aberta; `None` nas listas sem número.
    lists: Vec<Option<u64>>,
    /// Item aberto que ainda não virou bloco.
    item: Option<(usize, Option<u64>)>,
}

impl Reader {
    fn read(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => match &mut self.code {
                Some(code) => code.push_str(&text),
                None => self.push(&text, false),
            },
            Event::Code(text) => self.push(&text, true),
            Event::SoftBreak => self.push(" ", false),
            Event::HardBreak => self.push("\n", false),
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Heading { .. } => {
                self.flush();
                self.heading = true;
            }
            Tag::Paragraph => self.flush(),
            Tag::CodeBlock(_) => {
                self.flush();
                self.code = Some(String::new());
            }
            Tag::List(first) => {
                self.flush();
                self.lists.push(first);
            }
            Tag::Item => {
                self.flush();
                let depth = self.lists.len().saturating_sub(1);
                let number = self.lists.last_mut().and_then(|next| {
                    let number = *next;
                    *next = number.map(|number| number + 1);
                    number
                });
                self.item = Some((depth, number));
            }
            Tag::Strong => self.style.bold = true,
            Tag::Emphasis => self.style.italic = true,
            Tag::Link { dest_url, .. } if dest_url.starts_with("https://") => {
                self.style.link = Some(dest_url.into_string());
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Heading(_) | TagEnd::Paragraph | TagEnd::Item => {
                self.flush();
                self.heading = false;
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::CodeBlock => {
                if let Some(code) = self.code.take() {
                    self.blocks.push(Block::Code(code.trim_end().to_owned()));
                }
            }
            TagEnd::Strong => self.style.bold = false,
            TagEnd::Emphasis => self.style.italic = false,
            TagEnd::Link => self.style.link = None,
            _ => {}
        }
    }

    fn push(&mut self, text: &str, code: bool) {
        let span = Span {
            text: text.to_owned(),
            code,
            ..self.style.clone()
        };
        match self.text.last_mut() {
            Some(last)
                if (last.bold, last.italic, last.code, &last.link)
                    == (span.bold, span.italic, span.code, &span.link) =>
            {
                last.text.push_str(text);
            }
            _ => self.text.push(span),
        }
    }

    /// Fecha o bloco em andamento, se ele tiver texto.
    fn flush(&mut self) {
        let text = std::mem::take(&mut self.text);
        if text.iter().all(|span| span.text.trim().is_empty()) {
            return;
        }
        self.blocks.push(if self.heading {
            Block::Heading(text)
        } else if let Some((depth, number)) = self.item.take() {
            Block::Item {
                depth,
                number,
                text,
            }
        } else {
            Block::Paragraph(text)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Span {
        Span {
            text: text.into(),
            ..Span::default()
        }
    }

    fn item(depth: usize, number: Option<u64>, text: Vec<Span>) -> Block {
        Block::Item {
            depth,
            number,
            text,
        }
    }

    #[test]
    fn le_as_notas_geradas_pelo_commitizen() {
        let notes = "## v0.6.0 (2026-12-23)\n\n### Novidades\n\n- **gtk**: usa os nomes\n- mostra\n\n### Correções\n\n- **core**: confere\n";
        let bold = |text: &str| Span {
            bold: true,
            ..plain(text)
        };
        assert_eq!(
            parse_release(notes, "0.6.0"),
            [
                Block::Heading(vec![plain("Novidades")]),
                item(0, None, vec![bold("gtk"), plain(": usa os nomes")]),
                item(0, None, vec![plain("mostra")]),
                Block::Heading(vec![plain("Correções")]),
                item(0, None, vec![bold("core"), plain(": confere")]),
            ]
        );
    }

    #[test]
    fn so_remove_o_titulo_da_propria_versao() {
        for title in ["## Novidades", "## v0.6.1", "## v0.6.0-beta.1"] {
            assert_eq!(parse_release(title, "0.6.0").len(), 1, "{title}");
        }
        assert!(parse_release("# GF75 0.6.0", "0.6.0").is_empty());
        assert_eq!(parse_release("0.6.0", "0.6.0").len(), 1);
    }

    #[test]
    fn le_listas_aninhadas_e_numeradas() {
        assert_eq!(
            parse("3. um\n   - dentro\n4. dois\n\n   continua\n"),
            [
                item(0, Some(3), vec![plain("um")]),
                item(1, None, vec![plain("dentro")]),
                item(0, Some(4), vec![plain("dois")]),
                Block::Paragraph(vec![plain("continua")]),
            ]
        );
    }

    #[test]
    fn le_enfase_codigo_e_quebras() {
        assert_eq!(
            parse("um *dois* `a < b`\ntrês  \nquatro\n\n```sh\nmake\nmake install\n```\n"),
            [
                Block::Paragraph(vec![
                    plain("um "),
                    Span {
                        italic: true,
                        ..plain("dois")
                    },
                    plain(" "),
                    Span {
                        code: true,
                        ..plain("a < b")
                    },
                    plain(" três\nquatro"),
                ]),
                Block::Code("make\nmake install".into()),
            ]
        );
    }

    #[test]
    fn so_aceita_links_https() {
        let link = |target: &str| match &parse(&format!("[ver]({target})"))[..] {
            [Block::Paragraph(text)] => text[0].link.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(link("https://a.b/c"), Some("https://a.b/c".into()));
        for target in ["http://a.b", "file:///etc/passwd", "javascript:x", "#x"] {
            assert_eq!(link(target), None, "{target}");
        }
    }

    #[test]
    fn descarta_html() {
        assert_eq!(
            parse("<script>\nalert(1)\n</script>\n\num <b>dois</b>\n"),
            [Block::Paragraph(vec![plain("um dois")])]
        );
        assert!(parse("").is_empty());
    }
}
