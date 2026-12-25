// SPDX-License-Identifier: GPL-3.0-or-later

//! Procura versões novas no GitHub. Só avisa: nada é baixado nem instalado.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use gf75_core::{
    Channel, RELEASES_URL, Release, UpdateError, Updates, Version, is_check_due, read_releases,
    read_response,
};
use gtk::glib;
use soup::prelude::*;

use crate::i18n::tr;
use crate::preferences::Preferences;

/// Em segundos.
const TIMEOUT: u32 = 20;

/// De onde o app foi instalado. O empacotador informa em `GF75_CHANNEL`.
pub fn channel() -> Channel {
    Channel::new(
        option_env!("GF75_CHANNEL"),
        Path::new("/.flatpak-info").exists(),
    )
}

pub fn installed() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("o Cargo exige SemVer")
}

pub struct Updater {
    preferences: Preferences,
    pub installed: Version,
    url: String,
    /// Última resposta do GitHub. Mantém o aviso entre uma verificação e outra.
    cache: PathBuf,
    session: soup::Session,
    releases: RefCell<Option<Vec<Release>>>,
    checking: Cell<bool>,
}

impl Updater {
    /// `None` quando quem cuida das atualizações é a loja ou a distribuição.
    pub fn new(preferences: Preferences) -> Option<Rc<Self>> {
        channel().checks_updates().then(|| {
            let cache = glib::user_cache_dir().join("gf75").join("releases.json");
            Rc::new(Self::open(preferences, installed(), RELEASES_URL, cache))
        })
    }

    fn open(preferences: Preferences, installed: Version, url: &str, cache: PathBuf) -> Self {
        let releases = std::fs::read(&cache)
            .ok()
            .and_then(|body| read_releases(&body).ok());
        Self {
            preferences,
            installed,
            url: url.to_owned(),
            cache,
            // O GitHub recusa pedidos sem identificação. Vai só o nome do app.
            session: soup::Session::builder()
                .user_agent("gf75")
                .timeout(TIMEOUT)
                .build(),
            releases: RefCell::new(releases),
            checking: Cell::default(),
        }
    }

    /// Versões novas, pela última resposta recebida.
    pub fn updates(&self) -> Updates {
        Updates::new(
            self.releases.borrow().as_deref().unwrap_or_default(),
            &self.installed,
            self.preferences.prereleases(),
            self.preferences.ignored_version().as_ref(),
        )
    }

    /// Se é hora de verificar sem o usuário pedir.
    pub fn is_due(&self) -> bool {
        self.preferences.check_updates()
            && (self.releases.borrow().is_none()
                || is_check_due(self.preferences.last_check(), SystemTime::now()))
    }

    pub fn is_checking(&self) -> bool {
        self.checking.get()
    }

    /// Consulta o GitHub. Se falhar, continua valendo a resposta anterior.
    pub async fn check(&self) -> Result<(), UpdateError> {
        self.checking.set(true);
        let result = self.fetch().await;
        self.checking.set(false);
        // Insistir depois de atingir o limite só o prolongaria.
        if matches!(result, Ok(_) | Err(UpdateError::RateLimited)) {
            self.preferences.set_last_check(SystemTime::now());
        }
        let (body, releases) = result?;
        self.releases.replace(Some(releases));
        if let Err(error) = self.store(&body) {
            glib::g_warning!("gf75", "Não foi possível guardar as versões: {error}");
        }
        Ok(())
    }

    async fn fetch(&self) -> Result<(glib::Bytes, Vec<Release>), UpdateError> {
        let message =
            soup::Message::new("GET", &self.url).map_err(|_| UpdateError::InvalidResponse)?;
        if let Some(headers) = message.request_headers() {
            headers.replace("Accept", "application/vnd.github+json");
            headers.replace("X-GitHub-Api-Version", "2022-11-28");
        }
        let body = self
            .session
            .send_and_read_future(&message, glib::Priority::LOW)
            .await
            .map_err(|error| {
                glib::g_info!("gf75", "Verificação de atualizações: {error}");
                UpdateError::Network
            })?;
        let remaining = message
            .response_headers()
            .and_then(|headers| headers.one("x-ratelimit-remaining"));
        let status = u16::try_from(message.status_code()).unwrap_or_default();
        let releases = read_response(status, remaining.as_deref(), &body)?;
        Ok((body, releases))
    }

    fn store(&self, body: &[u8]) -> std::io::Result<()> {
        if let Some(directory) = self.cache.parent() {
            std::fs::create_dir_all(directory)?;
        }
        std::fs::write(&self.cache, body)
    }

    pub fn ignore(&self, version: &Version) {
        self.preferences.set_ignored_version(version);
    }
}

/// Por que a verificação pedida pelo usuário falhou.
pub fn describe(error: UpdateError) -> String {
    match error {
        UpdateError::Network => tr(
            "Could not reach GitHub. Check your internet connection",
            "Não foi possível acessar o GitHub. Verifique sua conexão com a internet",
        )
        .into(),
        UpdateError::RateLimited => tr(
            "Too many requests to GitHub from your network. Try again in an hour",
            "Muitos pedidos ao GitHub a partir da sua rede. Tente de novo em uma hora",
        )
        .into(),
        UpdateError::Server(status) => format!(
            "{} ({status})",
            tr(
                "GitHub could not answer. Try again later",
                "O GitHub não conseguiu responder. Tente mais tarde"
            )
        ),
        UpdateError::InvalidResponse => tr(
            "Unexpected answer from GitHub. Try again later",
            "Resposta inesperada do GitHub. Tente mais tarde",
        )
        .into(),
    }
}

#[cfg(test)]
pub mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    pub const RESPONSE: &str = r####"[
        {"tag_name": "v1.3.0", "published_at": "2026-12-24T10:00:00Z",
         "body": "## v1.3.0 (2026-12-24)\n\n### Novidades\n\n- **gtk**: adiciona <isto> & aquilo\n- veja a [página](https://exemplo.invalid/?a=1&b=2)\n\n### Correções\n\n- **core**: corrige `x < y`\n"},
        {"tag_name": "v1.2.1", "published_at": "2026-12-23T10:00:00Z",
         "body": "## v1.2.1 (2026-12-23)\n\n### Correções\n\n- **core**: uma correção com um texto comprido o bastante para ocupar mais de uma linha na janela\n"},
        {"tag_name": "v1.2.0", "published_at": "2026-12-22T10:00:00Z", "body": ""}
    ]"####;

    /// Sem rede: as releases vêm da resposta guardada.
    pub fn offline(preferences: Preferences, body: &str) -> Updater {
        let cache = temporary("offline");
        std::fs::write(&cache, body).unwrap();
        let updater = Updater::open(
            preferences,
            Version::new(1, 2, 0),
            "http://127.0.0.1:1/",
            cache.clone(),
        );
        std::fs::remove_file(cache).unwrap();
        updater
    }

    fn temporary(name: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!("gf75-{name}-{}-{next}", std::process::id()))
    }

    /// Responde uma vez e devolve o pedido recebido.
    fn serve(status: &str, body: &str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let serving = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8(request).unwrap()
        });
        (url, serving)
    }

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| context.block_on(future))
            .unwrap()
    }

    #[test]
    fn busca_guarda_e_reaproveita_a_resposta() {
        let (preferences, _) = crate::preferences::tests::in_memory();
        let cache = temporary("cache").join("releases.json");
        let (url, serving) = serve("200 OK", RESPONSE);
        let open = |url: &str| {
            Updater::open(
                preferences.clone(),
                Version::new(1, 2, 0),
                url,
                cache.clone(),
            )
        };
        let updater = open(&url);
        assert!(updater.is_due());
        assert_eq!(updater.updates(), Updates::default());
        assert_eq!(block_on(updater.check()), Ok(()));
        assert!(!updater.is_checking());
        assert!(!updater.is_due());
        assert_eq!(updater.updates().latest(), Some(&Version::new(1, 3, 0)));

        // Nada que identifique o usuário, nem a versão instalada.
        let request = serving.join().unwrap().to_lowercase();
        let mut headers: Vec<_> = request
            .lines()
            .skip(1)
            .filter_map(|line| Some(line.split_once(':')?.0))
            .collect();
        headers.sort_unstable();
        assert_eq!(
            headers,
            [
                "accept",
                "accept-encoding",
                "connection",
                "host",
                "user-agent",
                "x-github-api-version"
            ]
        );
        assert!(request.contains("user-agent: gf75\r\n"), "{request}");

        // Ao reabrir no mesmo dia, o aviso continua sem uma nova consulta.
        let reopened = open("http://127.0.0.1:1/");
        assert!(!reopened.is_due());
        assert!(reopened.updates().notify);
        reopened.ignore(&Version::new(1, 3, 0));
        assert!(!reopened.updates().notify);

        // Uma falha não apaga o que já se sabia.
        assert_eq!(block_on(reopened.check()), Err(UpdateError::Network));
        assert_eq!(reopened.updates().releases.len(), 2);
        preferences.set_check_updates(false);
        assert!(!open("http://127.0.0.1:1/").is_due());
        std::fs::remove_dir_all(cache.parent().unwrap()).unwrap();
    }

    #[test]
    fn falhas_nao_guardam_nada() {
        for (status, body, error, counts) in [
            ("429 X", "{}", UpdateError::RateLimited, true),
            ("500 X", "", UpdateError::Server(500), false),
            ("200 OK", "<html>", UpdateError::InvalidResponse, false),
        ] {
            let (preferences, _) = crate::preferences::tests::in_memory();
            let before = preferences.last_check();
            let cache = temporary("falha");
            let (url, serving) = serve(status, body);
            let updater = Updater::open(
                preferences.clone(),
                Version::new(1, 2, 0),
                &url,
                cache.clone(),
            );
            assert_eq!(block_on(updater.check()), Err(error));
            serving.join().unwrap();
            assert_eq!(preferences.last_check() != before, counts, "{status}");
            assert!(!cache.exists());
        }
    }
}
