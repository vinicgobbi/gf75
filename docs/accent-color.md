# Cor de destaque do sistema

O GF75 lê a cor de destaque (accent color) só pelo XDG Desktop Portal, na chave
`accent-color` do namespace `org.freedesktop.appearance`. Nem todo ambiente gráfico
fornece essa cor. Este documento registra o que a especificação diz, como reconhecer
cada situação e quais ambientes fornecem a cor.

Investigação feita em 2026-12-23. **Testado** quer dizer observado em execução;
**pesquisado** quer dizer lido no código-fonte ou nas issues de cada projeto, sem
executar.

## O que a especificação diz

A [interface Settings](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html)
define a chave assim:

- **Formato:** `(ddd)`, três números de ponto flutuante: vermelho, verde e azul, em sRGB.
- **Intervalo:** de 0 a 1 em cada canal.
- **Nenhuma cor definida:** valores fora do intervalo devem ser tratados como cor não
  definida. Não há um valor único para isso; o backend XApp usa `(-1.0, -1.0, -1.0)`.
- **Chave desconhecida:** a leitura devolve um erro.
- **Leitura:** `ReadOne`, da versão 2 da interface, ou `Read`, obsoleto, que existe nas
  duas versões e devolve o valor dentro de duas camadas de variante.
- **Mudança:** o sinal `SettingChanged` traz o namespace, a chave e o valor novo. Não há
  sinal para "a chave deixou de existir".

A chave foi documentada no xdg-desktop-portal 1.17.1. O portal só repassa o que o backend
do ambiente responde, então o que decide é o backend, e não a versão do portal.

## As quatro situações

| # | Situação | Como aparece na leitura | Origem |
|---|---|---|---|
| 1 | Portal indisponível | Sem barramento de sessão; erro `org.freedesktop.DBus.Error.ServiceUnknown` ou `NameHasNoOwner`; sem resposta no prazo | Testado: `ServiceUnknown`, com um nome inexistente |
| 2a | Nenhum backend com a interface Settings | Erro `org.freedesktop.DBus.Error.UnknownMethod` ("No such interface") | Testado |
| 2b | O backend não tem a chave | Erro `org.freedesktop.portal.Error.NotFound` | Testado |
| 3 | A chave existe, sem cor definida | Valor `(ddd)` fora de 0 a 1 | Pesquisado (XApp); reação do app **testada** com um portal simulado |
| 4 | Cor fornecida | Valor `(ddd)` entre 0 e 1 | Testado |

O portal também responde `NotFound` quando o backend tem a chave, mas falha ao responder.
De fora, isso não se distingue da situação 2b.

Valores inválidos nunca viram cor:

- fora do intervalo, `NaN` ou infinito: situação 3, como manda a especificação;
- tipo diferente de `(ddd)` na leitura: situação 2, porque o backend não implementa a chave
  corretamente.

## Como o app acompanha a cor

O `AccentWatcher`, no módulo `accent` do `gf75-core`, relê a cor sempre que algo pode ter
mudado:

- **`SettingChanged` da chave:** o valor que vem no sinal é ignorado, porque nem todo
  ambiente o manda no formato certo.
- **Entrada ou saída do portal ou de um backend dele:** pelo `NameOwnerChanged`.
- **Sem o portal:** também tenta de novo a cada 60 s.

Uma cor retirada pelo ambiente (situação 3) vale na hora. Já uma falha do portal (situações 1
e 2), depois de uma primeira resposta, só vale se durar mais de 2 s, para um reinício não
contar como perda da cor.

Na interface, em qualquer das situações 1 a 3:

- a opção **Usar cor do sistema** fica desativada, com o motivo, na iluminação e na reação ao
  áudio, e continua ligada se for a escolha guardada;
- se a cor sumiu com o app aberto, nada é gravado no teclado, a reação mantém a última cor e um
  aviso aparece uma vez, com a janela aberta;
- se o ambiente nunca a forneceu, a reação usa a cor já escolhida ou o azul da paleta;
- quando a cor volta, a sincronização continua.

## Compatibilidade

| Ambiente | Fornece a cor? | A partir de | Backend | Verificação |
|---|---|---|---|---|
| GNOME | Sim, sempre | GNOME 47 | `xdg-desktop-portal-gnome` 47 | **Testado** no GNOME 50.1 (Ubuntu 26.04); versão inicial pesquisada |
| KDE Plasma | Sim, sempre | Plasma 6.0 | `xdg-desktop-portal-kde` 6.0 | Pesquisado |
| Cinnamon | Depende do tema | XApp 1.1.1 (Linux Mint 22.2) | `xdg-desktop-portal-xapp` | Pesquisado |
| Xfce | Em geral, não | Depois do xfce4-session 4.20.0, só com o XApp instalado e um tema com a cor | `xdg-desktop-portal-xapp`; senão, `xdg-desktop-portal-gtk`, que não tem a chave | Pesquisado; caso do backend GTK **testado** em simulação |
| COSMIC | Sim, mas o sinal de troca vem com o tipo errado | COSMIC 1.0 | `xdg-desktop-portal-cosmic` | Pesquisado |
| Hyprland | Não, na configuração padrão | Não se aplica | `xdg-desktop-portal-hyprland` não tem Settings; o GTK não tem a chave | Pesquisado; caso do backend GTK **testado** em simulação |

A simulação usou o xdg-desktop-portal 1.21.1 e o `xdg-desktop-portal-gtk` 1.15.3 reais em um
barramento isolado, com `XDG_CURRENT_DESKTOP` igual a `XFCE` e a `Hyprland`. Ela mostra como o
portal responde com esse backend, mas não substitui um teste no ambiente de verdade.

No GNOME real, com o F75 no cabo, cerca de cinco trocas de cor nas Configurações chegaram ao
teclado na hora. A troca também funcionou com a janela fechada e na reação ao áudio (testado
em 2026-12-25, na mesma sessão da tabela).

### Observações por ambiente

- **GNOME:** o backend converte uma das nove cores do sistema e usa azul para qualquer outro
  valor. Por isso a situação 3 não acontece. Até o GNOME 46 a chave não existe (situação 2).
- **KDE Plasma:** a cor é a de seleção da paleta do Qt, então sempre há uma. O backend repete o
  sinal a cada troca de paleta, mesmo que a cor continue igual.
- **Cinnamon:** o XApp procura `accent_color` no tema GTK 3 e, sem ela, usa a chave
  `org.x.apps.portal accent-rgb`, vazia por padrão. Sem nenhuma das duas, responde
  `(-1, -1, -1)`, que é a situação 3. O tema Mint-Y define a cor. Trocar de tema pode fazer a
  cor aparecer ou sumir com o app aberto. O XApp já teve a chave, retirou-a na 1.0.5 e a trouxe
  de volta na 1.1.1. A 1.1.2 corrigiu o código que avisa a troca de tema.
- **Xfce:** não tem uma configuração própria de cor de destaque
  ([pedido em aberto](https://gitlab.xfce.org/xfce/xfce4-settings/-/issues/496)). Na versão
  4.20.0 do xfce4-session, o Settings vai para o backend GTK. O código atual do projeto passou
  a preferir o XApp. Não verifiquei em qual versão publicada essa mudança saiu.
- **COSMIC:** a leitura devolve `(ddd)`, mas o `SettingChanged` traz uma lista, `ad`
  ([issue 330](https://github.com/pop-os/xdg-desktop-portal-cosmic/issues/330), aberta).
- **Hyprland e outros compositores:** a configuração padrão é `hyprland;gtk`. O backend GTK
  [recusou a chave](https://github.com/flatpak/xdg-desktop-portal-gtk/issues/498), por ser neutro
  em relação ao ambiente. Um backend de terceiros pode fornecê-la, como o
  `xdg-desktop-portal-zenzai`.

O app não deve decidir pelo nome do ambiente. O mesmo ambiente pode fornecer a cor ou não,
conforme o backend instalado e o tema. Só a resposta do portal vale.

## App nativo e Flatpak

- **Mesma resposta:** na mesma sessão GNOME, `ReadOne` devolveu exatamente o mesmo valor fora
  do Flatpak e dentro de dois Flatpaks já instalados (testado).
- **Sem permissão extra:** o Flatpak libera o acesso a `org.freedesktop.portal.*` por padrão.
- **Sem alternativa ao portal:** dentro do Flatpak, o app não vê as configurações do sistema.
  Ler o GSettings do GNOME não serviria como plano B, e também não atenderia os outros
  ambientes.
- **Portal ausente:** é mais provável no app nativo, em um sistema mínimo sem
  xdg-desktop-portal.
- **Falta testar:** o próprio GF75 em Flatpak
  ([#25](https://github.com/vinicgobbi/gf75/issues/25)), incluindo o aviso de reinício do
  portal, que passa pelo filtro de D-Bus do Flatpak.

## Como conferir

```sh
gdbus call --session --dest org.freedesktop.portal.Desktop \
  --object-path /org/freedesktop/portal/desktop \
  --method org.freedesktop.portal.Settings.ReadOne org.freedesktop.appearance accent-color
```

Três números entre 0 e 1 são a situação 4. Três números fora disso são a situação 3. Um erro
corresponde às situações 1 e 2, conforme a tabela acima. Se `ReadOne` não existir, use `Read`.

Para ver como o GF75 classifica o ambiente, sem abrir o teclado:

```sh
cargo run -p gf75-core --example destaque
```

Com um tempo em segundos no fim, como `-- 60` depois de `destaque`, ele mostra cada mudança
até o tempo acabar.

## Fontes

- Especificação e portal:
  [definição da interface](https://github.com/flatpak/xdg-desktop-portal/blob/main/data/org.freedesktop.portal.Settings.xml),
  [implementação](https://github.com/flatpak/xdg-desktop-portal/blob/main/desktop-portal/settings.c) e
  [notas de versão](https://github.com/flatpak/xdg-desktop-portal/blob/main/NEWS.md)
- GNOME: [settings.c](https://gitlab.gnome.org/GNOME/xdg-desktop-portal-gnome/-/blob/main/src/settings.c) e
  [NEWS](https://gitlab.gnome.org/GNOME/xdg-desktop-portal-gnome/-/blob/main/NEWS)
- KDE: [settings.cpp](https://invent.kde.org/plasma/xdg-desktop-portal-kde/-/blob/master/src/settings.cpp)
- XApp: [settings.c](https://github.com/linuxmint/xdg-desktop-portal-xapp/blob/master/src/settings.c) e
  [changelog](https://github.com/linuxmint/xdg-desktop-portal-xapp/blob/master/debian/changelog)
- Xfce: [xfce-portals.conf](https://gitlab.xfce.org/xfce/xfce4-session/-/blob/master/xfce4-session/xfce-portals.conf)
- COSMIC: [main.rs](https://github.com/pop-os/xdg-desktop-portal-cosmic/blob/master/src/main.rs)
- Hyprland: [hyprland.portal](https://github.com/hyprwm/xdg-desktop-portal-hyprland/blob/master/hyprland.portal) e
  [hyprland-portals.conf](https://github.com/hyprwm/Hyprland/blob/main/assets/hyprland-portals.conf)
- GTK: [settings.c](https://github.com/flatpak/xdg-desktop-portal-gtk/blob/main/src/settings.c)
