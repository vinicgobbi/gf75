# Guia da interface

Padrões para toda tela nova ou alterada do `gf75-gtk`. Em caso de dúvida, valem as
[GNOME HIG](https://developer.gnome.org/hig/). Uma exceção precisa ser registrada aqui, com o motivo. As decisões por trás deste guia estão na
[auditoria](auditoria-interface.md#decisões).

## Versões

- Mínimas: libadwaita 1.5 e GTK 4.14, do Ubuntu 24.04.
- Um recurso mais novo só entra com verificação em tempo de execução e alternativa para a versão
  mínima.
- Nenhuma API descontinuada na versão mais recente do GTK, exceto como essa alternativa. Para
  conferir:

  ```sh
  cargo check -p gf75-gtk --features gtk/v4_22,adw/v1_9
  ```

## Componentes

| Necessidade | Usar | Evitar |
|---|---|---|
| Janela principal | `AdwApplicationWindow` com `AdwToolbarView` | `GtkHeaderBar` |
| Preferências | `AdwPreferencesDialog` | – |
| Outra janela secundária | `AdwDialog` com `AdwToolbarView` | `AdwPreferencesDialog`, `GtkDialog` |
| Pergunta ou confirmação | `AdwAlertDialog` | `GtkMessageDialog` |
| Estado que dura | `AdwBanner`, um por vez | toast |
| Evento ou resultado de uma ação | `AdwToast` | banner |
| Estado curto, como "Lendo…" | subtítulo da linha afetada | banner |
| Liga/desliga | `AdwSwitchRow` | `GtkCheckButton` |
| Escolha entre três ou mais | `AdwComboRow` | `GtkComboBox` |
| Número exato | `AdwSpinRow` | `GtkScale` |
| Nível aproximado | `GtkScale` em `AdwActionRow`, com o valor visível | – |
| Informação | `AdwActionRow` com a classe `property` | – |
| Lista longa ou dinâmica | `GtkListView` ou `GtkColumnView` | `GtkTreeView` |
| Atalhos | `AdwShortcutsDialog`, com reserva abaixo da 1.8 | – |

Avisos com `feedback::show_toast`, que não interpreta marcação, ou `show_urgent_toast`, que aparece mesmo
com outro na tela. Links com `feedback::open_link`, que avisa quando falha. O aviso aparece na janela onde
o usuário clicou.

Um botão com `suggested-action` ou `destructive-action` por tela, no máximo. Ações destrutivas pedem
confirmação ou oferecem desfazer.

### Menu principal

1. Itens do app: Detalhes do teclado, Verificar atualizações.
2. Itens padrão, no fim: Preferências, Atalhos de teclado, Sobre o GF75.
3. "Encerrar", sozinho, só com o segundo plano ligado. É uma exceção à HIG: nesse caso, fechar a
   janela não encerra o app.

Uma pergunta ou aviso ao encerrar mostra a janela antes, se ela estiver escondida.

## Estrutura

Uma tela tem um módulo, um template e um widget, com o mesmo nome:

| Tela | Módulo | Template | Tipo |
|---|---|---|---|
| Janela | `window.rs` | `window.ui` | `Gf75Window` |
| Iluminação | `lighting_page.rs` | `lighting_page.ui` | `Gf75LightingPage` |
| Reação ao áudio | `reaction_page.rs` | `reaction_page.ui` | `Gf75ReactionPage` |
| Cores, nas duas abas | `color_section.rs` | `color_section.ui` | `Gf75ColorSection` |
| Prévia | `keyboard_preview.rs` | – (desenho próprio) | `Gf75KeyboardPreview` |
| Preferências | `preferences_dialog.rs` | `preferences_dialog.ui` | `Gf75PreferencesDialog` |
| Detalhes do teclado | `details_dialog.rs` | `details_dialog.ui` | `Gf75DetailsDialog` |
| Novidades | `news_dialog.rs` | `news_dialog.ui` | `Gf75NewsDialog` |
| Sobre | `about_dialog.rs` | – (a partir do metainfo) | `AdwAboutDialog` |
| Atalhos | `shortcuts_dialog.rs` | `shortcuts_dialog.ui` e, antes da libadwaita 1.8, `shortcuts_window.ui` | `AdwShortcutsDialog` |

Módulos sem tela: `resources.rs` (GResource), `settings.rs` (GSettings), `worker.rs`, `session.rs`, `update.rs` e `i18n.rs`.

- Templates em `crates/gf75-gtk/resources/`, no GResource `/br/dev/vinicgobbi/gf75/`. O `build.rs` os
  compila com `glib-compile-resources`, como já faz com o schema, sem dependência nova.
- Textos em inglês, com `translatable="yes"` no template e `tr`, `tr_with` ou `mark`, do `i18n.rs`, no
  código. Depois de mudar um texto, `make update-po` atualiza `po/pt_BR.po`, e a CI falha se faltar
  traduzir. O português de Portugal usa a mesma tradução.
- O `po/update.py` acha os textos do código, porque o `xgettext` só lê Rust a partir da versão 0.24. Os
  textos dos templates, do `.desktop` e do metainfo ficam com o `xgettext`.
- No template: estrutura, textos, propriedades fixas e ações. No Rust: estado e comportamento.
- IDs em `snake_case`, iguais ao campo `#[template_child]`: `brightness_scale`, `apply_button`.
- Widgets criados em código só quando a quantidade depende dos dados, como as cores do gradiente e as
  notas das versões.

## Estado e dados

- Preferências no GSettings. Opção direta usa `settings.bind`; opção que depende de autorização grava
  só depois da resposta.
- Estado simples da tela em propriedades GObject, ligadas no template ou com `bind_property`.
- O estado da iluminação vem do `Draft`, do `gf75-core`. A tela só o mostra e envia mudanças.
- Closures de sinais com `glib::clone!` e `#[weak]`.

## Assincronia e camadas

- Nada lento na thread principal: teclado, rede, portal, áudio e arquivos.
- Trabalho assíncrono com `glib::spawn_future_local`; bloqueante com `gio::spawn_blocking`. Para
  arquivos cujo resultado a tela espera, `blocking::unblock`.
- O `gf75-core` não conhece o GTK nem os textos da interface.
- Só `worker.rs` acessa o teclado. As telas usam ações e o `Worker`, nunca `Keyboard` ou `DeviceNode`.

## Ações e teclado

- Todo comando é uma `GAction`: `app.` para o aplicativo, `win.` para a janela. Botões e menus usam
  `action-name`.
- Atalhos da [lista padrão](https://developer.gnome.org/hig/reference/keyboard.html) quando existirem.
  Nunca Super, nem Alt em atalhos.
- Todo atalho aparece na janela de atalhos.
- Todo controle com rótulo tem tecla de acesso, sem repetir na mesma janela. As duas abas e os botões
  dos avisos contam juntos. Ficam de fora os itens repetidos, como as cores do gradiente e as versões.

## Acessibilidade

- Todo controle tem nome acessível. Botão só com ícone tem dica e rótulo.
- Estado nunca indicado só por cor, opacidade ou ícone.
- Desativar um controle em foco exige devolver o foco depois.
- Linha com um controle próprio não recebe foco; o controle, sim.
- Imagem que muda o tempo todo tem descrição fixa.
- Toda faixa entra em `watch_banners`, que a anuncia: o leitor de tela não percebe um `AdwBanner`
  sozinho. Os toasts já são anunciados pela libadwaita.
- Escala que não começa em zero informa `value-min` 0 à acessibilidade. O Orca não desconta o mínimo e
  passaria de 100%.
- Botões repetidos com o mesmo texto têm nomes acessíveis diferentes, como "Página da versão 1.3.0".
- Contraste mínimo de 4,5:1 em textos desenhados pelo app.

## Cores e desenho

- Nenhuma cor fixa na interface. Nesta ordem: classe de estilo da libadwaita (`dim-label`, `accent`,
  `error`), `widget.color()` com transparência e, em CSS, `currentColor`.
- `var(--…)` só com GTK 4.16 ou mais recente.
- Exceção: cores que são dados, como os LEDs, a grade de cores e o arco-íris.
- Ícones simbólicos do tema padrão. Um ícone próprio entra no GResource.
- O ícone do app usa cores lisas da paleta do GNOME, na grade de 2 px. O simbólico tem as mesmas teclas:
  uma mudança em um vale para o outro.

## Layout

- Tudo funciona em 360×294 e com texto a 150%, sem cortes.
- Breakpoints em `sp`, que acompanham o tamanho do texto.
- Conteúdo com largura limitada por `AdwPreferencesPage` ou `AdwClamp`.

## Textos

Texto de origem em inglês americano, traduzido com gettext. Em português, só a primeira palavra e os
nomes próprios têm maiúscula. Em inglês:

| Onde | Estilo | Exemplo |
|---|---|---|
| Títulos, botões, menus, abas, dicas, linhas | Título | `Use System Color` |
| Subtítulos, itens de lista, avisos, toasts, corpo | Frase | `While media plays` |

Os títulos de linha seguem o estilo de título mesmo em listas e controles deslizantes, para ficarem
iguais dentro do grupo. A HIG pede estilo de frase nesses dois; é uma exceção nossa.

Os nomes dos efeitos são os do fabricante e ficam como ele escreve, mesmo na lista: `Rainbow Wheel`.

- Sem ponto final em texto de uma frase só. Com duas ou mais, todas têm ponto.
- Dicas curtas, sem repetir o rótulo do botão: `Restore Keyboard State`.
- Reticências (`…`) quando a ação ainda pede algo antes de acontecer: "Exportar…", mas não
  "Preferências".
- Apóstrofo e aspas curvos em inglês: `What’s New`.
- Frases inteiras com marcadores nomeados (`GF75 {version} is available`), nunca montadas por partes.
- Sem termos internos: HID, udev, portal, modo direto, bytes. O detalhe técnico vai para o log e para
  os Detalhes do teclado.
- Mensagem de erro: o que aconteceu e o que fazer. "Não foi possível ler o teclado. Reconecte o cabo e
  tente de novo."
- "O sistema", e não o nome do ambiente gráfico.

## Antes de concluir uma tela

- [ ] Claro, escuro e alto contraste
- [ ] 360×294, janela larga e texto a 150%
- [ ] Português e inglês
- [ ] Todas as ações só com o teclado, com o foco em ordem lógica
- [ ] Leitura com o Orca
- [ ] `cargo fmt`, `cargo clippy`, testes, `make check-data` e `make check-ui`
