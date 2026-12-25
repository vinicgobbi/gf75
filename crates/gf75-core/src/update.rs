// SPDX-License-Identifier: GPL-3.0-or-later

//! Versões novas do app, a partir das Releases do GitHub.
//!
//! Este módulo não acessa a rede: recebe a resposta pronta e decide o que mostrar.

use std::fmt;
use std::time::{Duration, SystemTime};

use semver::Version;
use serde::Deserialize;

use crate::notes::{self, Block};

/// Lista das releases. As 100 mais novas bastam.
pub const RELEASES_URL: &str = "https://api.github.com/repos/vinicgobbi/gf75/releases?per_page=100";
const PAGE: &str = "https://github.com/vinicgobbi/gf75/releases/tag/";
const INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Por que a verificação falhou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateError {
    /// Sem internet, ou a conexão falhou no meio.
    Network,
    /// Limite de requisições do GitHub atingido.
    RateLimited,
    /// Qualquer outra resposta que não seja de sucesso.
    Server(u16),
    /// Resposta que o app não entende.
    InvalidResponse,
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network => write!(f, "sem conexão com o GitHub"),
            Self::RateLimited => write!(f, "limite de requisições do GitHub atingido"),
            Self::Server(status) => write!(f, "o GitHub respondeu com o erro {status}"),
            Self::InvalidResponse => write!(f, "resposta inesperada do GitHub"),
        }
    }
}

impl std::error::Error for UpdateError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// Data de publicação, como `2026-12-25`.
    pub date: Option<String>,
    pub notes: Vec<Block>,
    /// Página da release.
    pub url: String,
    prerelease: bool,
}

/// O que interessa da resposta da API.
#[derive(Deserialize)]
struct Entry {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    published_at: Option<String>,
    body: Option<String>,
}

/// Lê a resposta da API. `remaining` é o cabeçalho `x-ratelimit-remaining`.
pub fn read_response(
    status: u16,
    remaining: Option<&str>,
    body: &[u8],
) -> Result<Vec<Release>, UpdateError> {
    match status {
        200 => read_releases(body),
        429 => Err(UpdateError::RateLimited),
        403 if remaining == Some("0") => Err(UpdateError::RateLimited),
        _ => Err(UpdateError::Server(status)),
    }
}

/// Lê a lista de releases, sem os rascunhos e as tags que não são versões.
pub fn read_releases(body: &[u8]) -> Result<Vec<Release>, UpdateError> {
    let entries: Vec<Entry> =
        serde_json::from_slice(body).map_err(|_| UpdateError::InvalidResponse)?;
    Ok(entries
        .into_iter()
        .filter(|entry| !entry.draft)
        .filter_map(|entry| {
            let tag = &entry.tag_name;
            let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
            let notes = entry.body.unwrap_or_default();
            Some(Release {
                notes: notes::parse_release(&notes, &version.to_string()),
                date: entry
                    .published_at
                    .and_then(|date| date.get(..10).map(str::to_owned)),
                url: format!("{PAGE}{tag}"),
                prerelease: entry.prerelease || !version.pre.is_empty(),
                version,
            })
        })
        .collect())
}

/// Versões mais novas que a instalada, da mais recente para a mais antiga.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Updates {
    pub releases: Vec<Release>,
    /// Se o usuário deve ser avisado: há versão nova, e ela não foi ignorada.
    pub notify: bool,
}

impl Updates {
    pub fn new(
        releases: &[Release],
        installed: &Version,
        prereleases: bool,
        ignored: Option<&Version>,
    ) -> Self {
        let mut releases: Vec<_> = releases
            .iter()
            .filter(|release| release.version > *installed)
            .filter(|release| prereleases || !release.prerelease)
            .cloned()
            .collect();
        releases.sort_by(|a, b| b.version.cmp(&a.version));
        let notify = releases
            .first()
            .is_some_and(|latest| ignored.is_none_or(|ignored| latest.version > *ignored));
        Self { releases, notify }
    }

    pub fn latest(&self) -> Option<&Version> {
        self.releases.first().map(|release| &release.version)
    }
}

/// Se já passou um dia desde a última verificação. Uma data no futuro, de quando
/// o relógio estava errado, não conta.
pub fn is_check_due(last: Option<SystemTime>, now: SystemTime) -> bool {
    last.and_then(|last| now.duration_since(last).ok())
        .is_none_or(|elapsed| elapsed >= INTERVAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    /// Resposta da API com as tags, na ordem dada. `extra` completa cada release.
    fn response(releases: &[(&str, &str)]) -> Vec<u8> {
        let entries: Vec<_> = releases
            .iter()
            .map(|(tag, extra)| {
                format!(
                    r####"{{"tag_name": "{tag}", "html_url": "https://exemplo.invalid", "assets": [],
                        "published_at": "2026-12-23T20:16:25Z",
                        "body": "## {tag} (2026-12-23)\n\n### Novidades\n\n- notas da {tag}\n"{extra}}}"####
                )
            })
            .collect();
        format!("[{}]", entries.join(",")).into_bytes()
    }

    fn releases(list: &[(&str, &str)]) -> Vec<Release> {
        read_response(200, Some("59"), &response(list)).unwrap()
    }

    fn found(updates: &Updates) -> Vec<String> {
        updates
            .releases
            .iter()
            .map(|release| release.version.to_string())
            .collect()
    }

    #[test]
    fn nenhuma_atualizacao() {
        let list = releases(&[("v1.2.0", ""), ("v1.1.0", "")]);
        for installed in ["1.2.0", "1.3.0"] {
            let updates = Updates::new(&list, &version(installed), true, None);
            assert_eq!(updates, Updates::default());
            assert_eq!(updates.latest(), None);
        }
        assert!(releases(&[]).is_empty());
    }

    #[test]
    fn uma_versao_nova() {
        let list = releases(&[("v1.2.1", ""), ("v1.2.0", "")]);
        let updates = Updates::new(&list, &version("1.2.0"), false, None);
        assert!(updates.notify);
        let [release] = &updates.releases[..] else {
            panic!("{updates:?}");
        };
        assert_eq!(release.version, version("1.2.1"));
        assert_eq!(release.date.as_deref(), Some("2026-12-23"));
        // Montado pelo app, sem confiar no endereço da resposta.
        assert_eq!(
            release.url,
            "https://github.com/vinicgobbi/gf75/releases/tag/v1.2.1"
        );
        assert_eq!(
            release.notes,
            notes::parse("### Novidades\n- notas da v1.2.1")
        );
    }

    #[test]
    fn varias_versoes_novas_sem_pular_nenhuma() {
        // Fora de ordem, e com 1.10 depois de 1.9: a comparação não é por texto.
        let list = releases(&[
            ("v1.9.0", ""),
            ("v1.2.1", ""),
            ("v1.10.0", ""),
            ("v1.2.0", ""),
            ("v1.3.0", ""),
        ]);
        let updates = Updates::new(&list, &version("1.2.0"), false, None);
        assert_eq!(found(&updates), ["1.10.0", "1.9.0", "1.3.0", "1.2.1"]);
        assert_eq!(updates.latest(), Some(&version("1.10.0")));
    }

    #[test]
    fn pre_releases_so_com_a_opcao() {
        let list = releases(&[
            ("v1.4.0-beta.1", r#", "prerelease": true"#),
            ("v1.3.1-beta.10", ""),
            ("v1.3.1-beta.2", ""),
            ("v1.3.1", r#", "prerelease": true"#),
            ("v1.3.0", ""),
        ]);
        let updates = |installed, prereleases| {
            found(&Updates::new(&list, &version(installed), prereleases, None))
        };
        assert_eq!(updates("1.2.0", false), ["1.3.0"]);
        assert_eq!(
            updates("1.2.0", true),
            [
                "1.4.0-beta.1",
                "1.3.1",
                "1.3.1-beta.10",
                "1.3.1-beta.2",
                "1.3.0"
            ]
        );
        // Quem está em uma versão de teste recebe a final.
        assert_eq!(updates("1.3.0-beta.1", false), ["1.3.0"]);
    }

    #[test]
    fn versao_ignorada() {
        let ignored = version("1.3.0");
        let mut list = releases(&[("v1.3.0", ""), ("v1.2.1", "")]);
        let updates =
            |list: &[Release]| Updates::new(list, &version("1.2.0"), false, Some(&ignored));
        // Sem aviso, mas a lista continua completa para quem a abrir.
        assert!(!updates(&list).notify);
        assert_eq!(found(&updates(&list)), ["1.3.0", "1.2.1"]);

        // Uma mais nova volta a avisar, e a ignorada continua na lista.
        list.extend(releases(&[("v1.4.0", "")]));
        assert!(updates(&list).notify);
        assert_eq!(found(&updates(&list)), ["1.4.0", "1.3.0", "1.2.1"]);
    }

    #[test]
    fn ignora_rascunhos_e_tags_que_nao_sao_versoes() {
        let list = releases(&[
            ("v2.0.0", r#", "draft": true"#),
            ("nightly", ""),
            ("v1.9", ""),
            ("1.4.0", ""),
        ]);
        let updates = Updates::new(&list, &version("1.2.0"), true, None);
        assert_eq!(found(&updates), ["1.4.0"]);
    }

    #[test]
    fn aceita_release_sem_notas_e_sem_data() {
        let list = read_releases(br#"[{"tag_name": "v1.0.0", "body": null}]"#).unwrap();
        assert!(list[0].notes.is_empty());
        assert_eq!(list[0].date, None);
    }

    #[test]
    fn distingue_as_falhas() {
        for (status, remaining, body, error) in [
            (403, Some("0"), "{}", UpdateError::RateLimited),
            (429, None, "{}", UpdateError::RateLimited),
            (403, Some("10"), "{}", UpdateError::Server(403)),
            (500, None, "", UpdateError::Server(500)),
            (404, Some("10"), "{}", UpdateError::Server(404)),
            (200, None, "<html>", UpdateError::InvalidResponse),
            (
                200,
                None,
                r#"{"message": "x"}"#,
                UpdateError::InvalidResponse,
            ),
            (200, None, "", UpdateError::InvalidResponse),
        ] {
            assert_eq!(
                read_response(status, remaining, body.as_bytes()),
                Err(error),
                "{status} {body}"
            );
        }
        assert_eq!(UpdateError::Network.to_string(), "sem conexão com o GitHub");
    }

    #[test]
    fn verifica_uma_vez_por_dia() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let hours = |hours: u64| Duration::from_secs(hours * 60 * 60);
        assert!(is_check_due(None, now));
        assert!(!is_check_due(Some(now), now));
        assert!(!is_check_due(Some(now - hours(23)), now));
        assert!(is_check_due(Some(now - hours(24)), now));
        // O relógio foi corrigido para trás.
        assert!(is_check_due(Some(now + hours(48)), now));
    }
}
