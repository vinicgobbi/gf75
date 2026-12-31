# GF75

*[English](#english)*

Aplicativo nativo para Linux que controla a iluminação RGB do teclado
**Epomaker x Aula F75**, com sincronização com a cor de destaque (accent color)
do sistema. Escrito em Rust com GTK4 e libadwaita.

Site: [gf75.vinicgobbi.dev.br](https://gf75.vinicgobbi.dev.br/pt-br/)

<img src="data/screenshots/principal.png" width="480" alt="Janela principal do GF75, com a prévia do teclado e as opções de efeito, cor, brilho e velocidade">

## Recursos

- Prévia do teclado, que mostra os ajustes antes de aplicá-los, mesmo sem o teclado
  conectado
- Detecção do teclado e do modo de conexão
- Efeito Estático, de cor fixa, e 14 efeitos animados do próprio teclado, com brilho e
  velocidade
- Cores predefinidas, seletor de cor livre e modo multicolorido nos efeitos
- Sincronização com a cor de destaque do sistema, nos
  [ambientes que a fornecem](#cor-do-sistema)
- Reação ao áudio, com seis efeitos, sempre ativa ou só com mídia tocando
- Execução em segundo plano e início automático, ambos opcionais
- Liga/desliga dos LEDs
- Interface em português e em inglês, conforme o idioma do sistema

## Prévia e ajustes

Os ajustes aparecem primeiro na prévia, no topo da janela. Nada é enviado ao teclado
até você clicar em **Aplicar**. Enquanto houver ajustes pendentes, a aba Iluminação fica
marcada com um ponto, e o botão **Descartar** volta a prévia e os controles ao que está no
teclado.

<img src="data/screenshots/pendente.png" width="480" alt="Ajustes pendentes, com a prévia em rosa, o ponto na aba Iluminação e os botões Descartar e Aplicar">

Sem o teclado no cabo, a prévia e os controles continuam disponíveis, com o último
estado lido pelo app. Um aviso no topo explica por que não dá para aplicar. Os ajustes
ficam guardados até o teclado ser conectado pelo cabo.

## Cor do sistema

Com **Usar cor do sistema** ligada, o teclado acompanha a cor de destaque escolhida nas
configurações do sistema. O app só a oferece quando o ambiente gráfico a informa pelo XDG
Desktop Portal:

| Ambiente | Informa a cor? |
|---|---|
| GNOME 47 ou mais recente | Sim |
| KDE Plasma 6 | Sim* |
| COSMIC | Sim* |
| Cinnamon (Linux Mint 22.2 ou mais recente) | Depende do tema* |
| Xfce e Hyprland | Em geral, não* |

\* Conforme o código de cada projeto, sem teste no ambiente real. Detalhes em
[accent-color.md](docs/accent-color.md).

Nos demais ambientes, a opção fica desativada e diz o motivo, e o resto do app funciona
normalmente. Se a cor deixar de ser informada, o teclado mantém a última e o app avisa.
Quando ela voltar, a sincronização continua sozinha.

## Reação ao áudio

Na aba **Reação ao áudio**, as teclas acendem com o som do computador. A reação pode
ficar sempre ativa ou só enquanto um player estiver tocando mídia. Com a mídia pausada
ou em silêncio, o teclado volta ao próprio efeito.

| Efeito | Como reage |
|---|---|
| Pulso | O teclado todo acompanha as batidas |
| Espectro | Barras por frequência, com os graves à esquerda |
| Centro | O espectro espelhado, com os graves no meio |
| Medidor | Uma barra que sobe com o volume |
| Ondas | Cada batida solta uma onda de baixo para cima |
| Faíscas | Teclas acendem ao acaso com os agudos |

As cores são escolhidas como na iluminação: a cor do sistema, as mesmas predefinidas,
outra cor livre ou o multicolorido do teclado. Há ainda um gradiente com várias cores,
da esquerda para a direita.

<img src="data/screenshots/reacao.png" width="480" alt="Aba Reação ao áudio, com o efeito Espectro na prévia em vermelho, roxo e azul">

Nada é gravado no teclado: o app envia as cores enquanto a reação está ativa e, quando
ela para ou o app fecha, o teclado volta sozinho ao próprio efeito em cerca de 2 s.
Detalhes em [audio.md](docs/audio.md).

## Conexões

| Modo | Suporte |
|---|---|
| Cabo USB | Controle da iluminação e reação ao áudio |
| Dongle 2.4 GHz | Apenas detecção; a prévia funciona |
| Bluetooth | Apenas detecção; a prévia funciona |
| Sem teclado | A prévia funciona |

## Limitações

- Funciona só com o Epomaker x Aula F75 (`258a:010c`). Outros modelos são recusados,
  mesmo os parecidos.
- Foi testado em um único teclado, de revisão USB `1100`. Em outras revisões, só cor
  fixa, brilho e liga/desliga ficam liberados, até que alguém
  [relate e teste](docs/protocolo.md#relatar-uma-revisão-nova) a revisão. A do seu
  teclado aparece em **Detalhes do teclado**, no menu.
- Os **Detalhes do teclado** também mostram o sistema escolhido (Windows, Android ou
  Mac), a trava da tecla Win e o modo do knob. O app só mostra esses estados: a troca
  é feita no próprio teclado.
- Quatro efeitos (Arco-íris dos sonhos, Moinho giratório, Cachoeira colorida e Flor
  desabrochando) usam cores próprias, que o app nunca altera. Neles, só há brilho e
  velocidade.
- Três efeitos do teclado não acenderam nos testes e não são oferecidos.
- O teclado não guarda qual efeito estava em uso ao desligar a iluminação. Ao religar,
  o app volta ao último que viu ou, se foi reaberto, ao último que aplicou.
- Uma cor que não esteja na paleta de fábrica ocupa, no teclado, o lugar do vermelho
  daquele efeito. Para devolvê-lo, aplique **Vermelho** no mesmo efeito.
- A sincronização não altera o teclado se a iluminação estiver desligada ou se o
  efeito em uso tiver cores próprias.
- A prévia mostra os efeitos parados, como uma aproximação. Nos efeitos que só acendem
  enquanto você digita, ela mostra a cor escolhida acesa.
- Enquanto a reação ao áudio lê o som, o sistema pode mostrar o ícone de microfone em
  uso, como faz o GNOME, mesmo sem usar o microfone. No modo **Sempre**, o ícone fica o
  tempo todo.
- Enquanto a reação controla os LEDs, o botão **Aplicar** fica desativado, e a
  sincronização com a cor do sistema muda só a cor da reação. A cor do efeito do
  teclado é gravada uns 3 s depois que a reação para. No modo **Sempre**, só quando
  ela é desligada.
- Se o computador for desligado antes disso, o teclado fica com a cor anterior até o
  app abrir de novo. No início automático, a cor é aplicada sozinha; ao abrir a janela,
  ela aparece pronta para **Aplicar**.
- Sem o teclado, a prévia mostra o último estado que o app leu. Se ele foi alterado
  por outro programa depois disso, a diferença só aparece ao conectar o cabo.

## Segurança

O GF75 não altera firmware nem envia comandos de bootloader. Somente comandos de
iluminação documentados e validados são usados, sem necessidade de root. Veja o
[protocolo](docs/protocolo.md).

## Compilar e executar

É preciso ter o Rust 1.92 ou mais recente, os pacotes de desenvolvimento do GTK4,
da libadwaita 1.5 ou mais recente, da libsoup 3 e do PipeWire, e a libclang, usada para
gerar as ligações com o PipeWire. No Ubuntu 24.04 e posteriores:

```sh
sudo apt install libgtk-4-dev libadwaita-1-dev libsoup-3.0-dev libpipewire-0.3-dev libclang-dev gettext
cargo run -p gf75-gtk
```

## Instalar

Os pacotes `.deb` (Ubuntu 24.04 e Debian 13, ou mais recentes) e `.rpm` (Fedora 44 e 45)
ficam nas [releases](https://github.com/vinicgobbi/gf75/releases), para computadores
x86_64. Eles já incluem a regra udev:

```sh
sudo apt install ./gf75_*_amd64.deb     # Ubuntu e Debian
sudo dnf install ./gf75-*.x86_64.rpm    # Fedora
```

Depois, desconecte e reconecte o cabo do teclado.

### A partir do código

Para instalar em `/usr/local`, com o atalho no menu e a regra udev:

```sh
make
sudo make install
```

Depois, desconecte e reconecte o cabo do teclado.

Para remover, primeiro desligue **Iniciar com a sessão** nas preferências do app e
encerre-o com Ctrl+Q. Em seguida:

```sh
sudo make uninstall
```

As preferências ficam na sua conta. Para apagá-las também:

```sh
dconf reset -f /br/dev/vinicgobbi/gf75/
```

### Empacotar para uma distribuição

Compile com `make build CHANNEL=distro`. Isso desliga a verificação de atualizações do
app, porque quem cuida delas é o gerenciador de pacotes. No Flatpak, ela já fica desligada
sem nenhuma opção.

## Atualizações

Os pacotes das releases não vêm de um repositório, então o sistema não os atualiza
sozinho. Por isso, o GF75 procura versões novas uma vez por dia, ao abrir o app ou a
janela, e avisa quando há uma. **Ver novidades** mostra o que mudou em cada versão desde
a instalada.

O app **não baixa nem instala nada**: baixe o pacote novo na página da versão e instale-o
como da primeira vez.

- **Verificar atualizações**, no menu, procura na hora.
- **Ignorar esta versão** esconde o aviso até sair uma mais nova.
- Nas preferências, é possível desligar a verificação automática e incluir as versões de
  teste.

Esse é o único acesso do app à internet: um pedido por HTTPS à lista de
[releases](https://github.com/vinicgobbi/gf75/releases) na API do GitHub, sem conta nem
dados seus. Como em qualquer site, o GitHub vê o endereço IP. A última resposta fica em
`~/.cache/gf75/`.

## Acesso ao teclado

Por padrão, só o root acessa o canal de iluminação. A regra udev libera esse acesso
para o usuário com a sessão ativa, apenas no cabo USB.

Os pacotes e o `sudo make install` já instalam a regra. No Flatpak, siga a
[seção própria](#acesso-no-flatpak). Para rodar sem instalar, use a cópia deste
repositório:

```sh
sudo install -m 644 data/udev/70-gf75.rules /etc/udev/rules.d/
sudo udevadm control --reload
```

Depois, desconecte e reconecte o cabo. Para remover:

```sh
sudo rm /etc/udev/rules.d/70-gf75.rules
sudo udevadm control --reload
```

> **Atenção:** o teclado usa a mesma interface para a iluminação e para parte das
> teclas. Com a regra instalada, programas executados pelo seu usuário podem ler a
> digitação enviada por esse canal.

### Acesso no Flatpak

O Flatpak não pode alterar o sistema, então a regra udev precisa ser instalada à parte,
uma vez só:

1. Baixe
   [`70-gf75.rules`](https://raw.githubusercontent.com/vinicgobbi/gf75/main/data/udev/70-gf75.rules).
2. Na pasta em que o arquivo foi salvo, copie a regra e recarregue o udev:

   ```sh
   sudo install -m 644 70-gf75.rules /etc/udev/rules.d/
   sudo udevadm control --reload
   ```

3. Desconecte e reconecte o cabo.

O app também precisa da permissão do Flatpak para acessar dispositivos. Se ela foi
retirada, o app avisa que precisa de uma permissão, mesmo com o cabo conectado. Para
devolvê-la, rode os comandos abaixo e abra o app de novo:

```sh
flatpak override --user --device=all br.dev.vinicgobbi.gf75
flatpak kill br.dev.vinicgobbi.gf75
```

O segundo encerra o app, que pode estar em segundo plano. Se ele já estiver fechado, o
comando só avisa que não está em execução.

## Solução de problemas

**Nenhum teclado encontrado:** o aviso no topo da janela pede o cabo. Use o cabo USB e
coloque a chave lateral do teclado no modo com fio. Confira se ele aparece em `lsusb` como
`258a:010c`.

**"Este teclado não é um F75 compatível":** o teclado no cabo usa o mesmo identificador
do F75, mas tem outros dados. O app não altera nada nele. O motivo aparece em **Detalhes
do teclado**, no menu, com um botão para copiar.

**Sem acesso ao teclado:** instale a [regra udev](#acesso-ao-teclado) e reconecte o
cabo. Se continuar, confira se o arquivo está em `/usr/lib/udev/rules.d/` ou em
`/etc/udev/rules.d/` e se você está usando a sessão local, não uma sessão remota.

**"O app precisa de uma permissão":** o teclado está no cabo, mas o Flatpak não deixa o app
acessar dispositivos. Veja [Acesso no Flatpak](#acesso-no-flatpak).

**A opção "Usar cor do sistema" está desativada:** o texto abaixo dela diz o motivo.

| Motivo | O que fazer |
|---|---|
| Falta um componente do sistema | Instale o `xdg-desktop-portal` e o backend do seu ambiente, e reinicie a sessão |
| Seu ambiente não fornece uma cor de destaque | Veja os [ambientes com suporte](#cor-do-sistema) |
| Nenhuma cor de destaque definida | Escolha uma cor ou um tema com cor de destaque nas configurações do sistema |

Este comando deve mostrar três números entre 0 e 1:

```sh
gdbus call --session --dest org.freedesktop.portal.Desktop \
  --object-path /org/freedesktop/portal/desktop \
  --method org.freedesktop.portal.Settings.ReadOne org.freedesktop.appearance accent-color
```

**O app não inicia com a sessão:** desligue e ligue **Iniciar com a sessão** nas
preferências. Isso é necessário se o programa mudou de lugar, por exemplo ao trocar a
instalação manual pelo pacote.

**Quero o app em outro idioma:** ele segue o sistema: português, ou inglês nos demais
idiomas. Para testar o outro, encerre o app e execute `LANGUAGE=pt_BR gf75` ou
`LANGUAGE=en gf75`.

**Outro problema:** abra uma [issue](https://github.com/vinicgobbi/gf75/issues) com a
versão do app, a distribuição e a mensagem mostrada. Em uma falha do teclado, inclua os
**Detalhes técnicos**, que podem ser copiados em **Detalhes do teclado**, no menu. Para ver
mais detalhes, encerre o app com Ctrl+Q e execute `G_MESSAGES_DEBUG=gf75 gf75` em um
terminal.

## Se algo der errado

Se o teclado se comportar de forma estranha, siga esta ordem:

1. Desconecte o cabo, espere alguns segundos e conecte de novo.
2. Se não resolver, segure **Fn + Esc** por 3 segundos. Segundo o
   [manual do F75](https://epomaker.com/cdn/shop/files/AULA_F75_Manual_56297d8c-b7f5-4fdf-aa17-c3e997b92a85.pdf),
   isso volta o teclado à configuração de fábrica.

Quem faz isso é o próprio teclado. O GF75 não participa: o atalho funciona com o app
fechado, e o app nunca envia um comando de restauração.

> **Atenção:** toda a configuração do teclado é perdida, não só a iluminação. Macros e
> teclas remapeadas em outro programa podem ser apagadas.

Depois, abra o app e aplique de novo a cor ou o efeito. O atalho foi testado no teclado
de referência, que não tinha macros. Se 3 segundos não bastarem, segure um pouco mais:
outro projeto relata 5.

## Desenvolvimento

O trabalho é organizado em [milestones](https://github.com/vinicgobbi/gf75/milestones)
e [issues](https://github.com/vinicgobbi/gf75/issues). Cada etapa tem uma branch
própria, integrada à `development` e depois à `main`.

Os padrões da interface estão no [guia](docs/guia-interface.md). Antes de enviar uma
mudança, rode as mesmas verificações da CI:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
make check-data   # traduções, atalho, metainfo e esquema
make check-ui     # telas, em um servidor gráfico próprio
```

### Publicar uma versão

O workflow [Release](https://github.com/vinicgobbi/gf75/actions/workflows/release.yml) é
disparado manualmente, a partir da `main`. Ele roda as verificações, calcula a versão
pelos commits com o [commitizen](https://commitizen-tools.github.io/commitizen/), gera e
testa os pacotes e só então envia o commit de versão, a tag e a release.

Por padrão, ele apenas simula: gera os pacotes como artefatos, sem publicar nada. Para
publicar, desmarque **Simular**.

Antes de uma versão final, escreva os destaques em
[packaging/destaques.toml](packaging/destaques.toml), em inglês e português. Eles vão para
o metainfo, lido pelas lojas e pela janela Sobre. Sem eles, o workflow falha. As notas da
release vêm dos commits `feat`, `fix`, `perf` e `refactor` e das quebras de
compatibilidade.

Para uma versão de teste, marque também **Versão de teste**. Ela sai como `0.7.0-beta.1`,
marcada como pre-release, e só é avisada a quem incluiu as versões de teste nas
preferências. As mudanças dela entram de novo nas notas da versão final.

Depois de publicar uma versão final, o workflow dispara o deploy do
[site](https://github.com/vinicgobbi/gf75-website), que mostra a última versão. Ele usa o
segredo `SITE_DEPLOY_TOKEN`, um token restrito ao `gf75-website` com `Actions: write`. Se
o aviso falhar, a release continua valendo e o site se atualiza sozinho em até um dia.

Depois, traga o commit de versão para a `development`:

```sh
git switch development && git pull && git merge origin/main
```

## Licença

[GPL-3.0-or-later](LICENSE). Os pacotes trazem também as licenças das bibliotecas Rust
usadas.

Projeto independente, sem vínculo com Epomaker ou Aula.

## English

GF75 is a native Linux app that controls the RGB lighting of the **Epomaker x Aula F75**
keyboard and can keep it in sync with the system accent color. The interface is available
in English and Brazilian Portuguese.

Website: [gf75.vinicgobbi.dev.br](https://gf75.vinicgobbi.dev.br/)

It offers the Static effect, with a solid color, and 14 of the keyboard's animated
effects, with brightness and speed.
Ten of them accept any color. The other four use their own colors, which GF75 never
changes.

Changes show up first in a preview of the keyboard, and nothing is sent to it until you
click **Apply**. While there are pending changes, a dot marks the Lighting tab, and
**Discard** goes back to what is on the keyboard. The preview also works without the
keyboard, showing the last state the app read.

<img src="data/screenshots/main.png" width="480" alt="GF75 main window, with the keyboard preview and the effect, color, brightness and speed options">

**Use System Color** is only available when the desktop environment provides an accent
color through the XDG Desktop Portal. It has been tested on GNOME, which provides one since
version 47. KDE Plasma 6 and COSMIC should work too. Elsewhere the option is disabled and
says why, and everything else keeps working. If the color stops being provided, the
keyboard keeps the last one.

The **Audio Reaction** tab makes the keys light up with the computer's sound, always or
only while media is playing. There are six effects: Pulse, Spectrum, Center, Meter, Waves
and Sparks. Colors are chosen as in the lighting tab, plus a left-to-right gradient.
Nothing is written to the keyboard: when the reaction stops, it returns to its own
effect. While the sound is read, the system may show the microphone icon, as GNOME does,
but the microphone is not used.

<img src="data/screenshots/reaction.png" width="480" alt="Audio Reaction tab, with the Spectrum effect in red, purple and blue on the preview">

Lighting can only be changed over the USB cable. The 2.4 GHz receiver and Bluetooth are
detected, but not controlled. The app never touches the firmware. Only USB revision
`1100` of the keyboard has been tested: on any other, only solid color, brightness and
on/off are available. **Keyboard Details**, in the menu, shows the revision of yours,
along with the selected system (Windows, Android or Mac), the Win key lock and the knob
mode. Those can only be changed on the keyboard itself.

Download the `.deb` or `.rpm` package from the
[releases](https://github.com/vinicgobbi/gf75/releases), install it, then reconnect the
cable:

```sh
sudo apt install ./gf75_*_amd64.deb     # Ubuntu 24.04+ and Debian 13+
sudo dnf install ./gf75-*.x86_64.rpm    # Fedora 44 and 45
```

### Updates

These packages do not come from a repository, so GF75 looks for new versions once a day
and tells you when there is one, with the changes in each version (in Portuguese). It
**never downloads or installs anything**. **Check for Updates**, in the menu, looks right
away, and the automatic check can be turned off in the preferences.

This is the app's only internet access: one HTTPS request to the list of releases on the
GitHub API, with no account or personal data. In the Flatpak version, and in packages
built with `make build CHANNEL=distro`, the check is always off.

### Keyboard access

By default, only root can reach the lighting channel. A udev rule grants access to the
user of the active session, only over the USB cable. The packages already include it. On
Flatpak, follow [its own section](#access-on-flatpak). To remove the rule:

```sh
sudo rm /etc/udev/rules.d/70-gf75.rules
sudo udevadm control --reload
```

> **Warning:** the keyboard uses the same interface for the lighting and for some of the
> keys. With the rule installed, programs run by your user can read the keystrokes sent
> through that channel.

### Access on Flatpak

Flatpak cannot change the system, so the udev rule has to be installed separately, only
once:

1. Download
   [`70-gf75.rules`](https://raw.githubusercontent.com/vinicgobbi/gf75/main/data/udev/70-gf75.rules).
2. In the folder where you saved it, copy the rule and reload udev:

   ```sh
   sudo install -m 644 70-gf75.rules /etc/udev/rules.d/
   sudo udevadm control --reload
   ```

3. Disconnect and reconnect the cable.

The app also needs the Flatpak permission to access devices. If it was removed, the app
says it needs a permission, even with the cable connected. To give it back, run the
commands below and open the app again:

```sh
flatpak override --user --device=all br.dev.vinicgobbi.gf75
flatpak kill br.dev.vinicgobbi.gf75
```

The second one closes the app, which may be running in the background. If it is already
closed, the command only says that it is not running.

### If something goes wrong

If the keyboard behaves strangely, follow this order:

1. Disconnect the cable, wait a few seconds and connect it again.
2. If that does not help, hold **Fn + Esc** for 3 seconds. According to the
   [F75 manual](https://epomaker.com/cdn/shop/files/AULA_F75_Manual_56297d8c-b7f5-4fdf-aa17-c3e997b92a85.pdf),
   this returns the keyboard to its factory settings.

The keyboard does this by itself. GF75 takes no part in it: the shortcut works with the
app closed, and the app never sends a reset command.

> **Warning:** all of the keyboard's settings are lost, not only the lighting. Macros and
> keys remapped in another program may be erased.

Then open the app and apply the color or effect again. The shortcut was tested on the
reference keyboard, which had no macros. If 3 seconds are not enough, hold it a little
longer: another project reports 5.

### Report an untested revision

Open an [issue](https://github.com/vinicgobbi/gf75/issues) with the keyboard you bought,
its layout (ANSI or ISO) and the output of this command, which only reads system data:

```sh
cargo run -p gf75-core --example identidade
```

Without the source code, this shows at least the revision. `lsusb` writes `1100` as
`11.00`:

```sh
lsusb -v -d 258a:010c 2>/dev/null | grep bcdDevice
```

Do not run tests that write to the keyboard on your own: they need guidance in the issue,
a backup and a second keyboard at hand.
