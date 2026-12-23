# Protocolo de iluminação do F75

Este documento reúne o que se sabe sobre o protocolo usado para controlar a
iluminação do Epomaker x Aula F75 pelo cabo USB. Ele define o que o GF75 pode
enviar ao teclado.

> **Situação:** levantado a partir de fontes públicas e validado no teclado de
> referência em 2026-12-21, pelo cabo USB: leitura
> ([#4](https://github.com/vinicgobbi/gf75/issues/4)) e gravação
> ([#5](https://github.com/vinicgobbi/gf75/issues/5)). Só um teclado foi testado.
> Dos 17 [efeitos nativos](#efeitos-nativos), 14 foram validados. O
> [modo direto](#modo-direto) foi validado em 2026-12-22.

## Regras de segurança

1. Só enviar os comandos da [lista permitida](#comandos-permitidos).
2. Nunca usar o report `0x05`, que dá acesso ao bootloader.
3. Nunca testar comandos desconhecidos, nem mesmo de leitura.
4. Só enviar comandos pelo cabo USB.
5. Confirmar o modelo antes de qualquer gravação.
6. Nunca gravar um bloco montado do zero: ler, validar, alterar só os campos
   necessários, gravar e reler.
7. Diante de uma resposta inesperada, não gravar. Uma leitura malformada pode ser
   repetida até duas vezes; uma gravação, nunca.

## Como o protocolo foi levantado

O projeto ainda não fez capturas próprias do software oficial. As informações vêm
da documentação e do código dos projetos abaixo, consultados em 2026-12-21, e do
descritor HID do teclado de referência, lido do sistema sem abrir o dispositivo.
O OpenRGB e o driver online oficial foram consultados em 2026-12-23.

| Fonte | Método declarado | Licença |
|---|---|---|
| [keylux][keylux] | Capturas do software oficial com USBPcap e testes no teclado | Apache-2.0 |
| [f75-studio][studio] | Análise estática do software oficial e testes no teclado | Nenhuma |
| [aula-f75-linux (cloudglides)][cloudglides] | Projetos anteriores, análise estática e testes no teclado | MIT |
| [aula-f75-linux (daschinmoy21)][daschinmoy] | Projetos anteriores e testes no teclado | Nenhuma |
| [aula-f75-linux-control][nithin] | Não detalhado; analisado pelo código | MIT |
| [f75-macos-app][rrishi] | Projetos anteriores e testes no teclado | MIT |
| [Aula-Manager][aulamanager] | Testes no teclado | MIT |
| [sinowealth-kb-tool][skt] | Ferramenta de leitura e gravação de firmware | MIT |
| [Driver online oficial][online] | Leitura do código da página, sem executá-la nem conectar o teclado | Proprietária |
| [OpenRGB][openrgb] | Tabela de modelos com layout próprio para cada um | GPL-2.0-or-later |

As fontes servem como referência de fatos. Nenhum código foi copiado, inclusive
porque algumas não têm licença.

Vários desses projetos citam uns aos outros. Por isso, a concordância entre eles
reduz a dúvida, mas não equivale a confirmações independentes.

### Graus de confiança

| Grau | Significado |
|---|---|
| **Observado** | Visto no teclado de referência do projeto |
| **Alto** | Várias fontes concordam, com teste em hardware relatado |
| **Médio** | Uma fonte com teste relatado, ou várias sem detalhar o teste |
| **Baixo** | Fontes divergem, ou o dado é uma dedução |

## Identificação

### Modos de conexão

| Modo | VID:PID | Confiança | Suporte no GF75 |
|---|---|---|---|
| Cabo USB | `258a:010c` | Observado | Iluminação |
| Dongle 2.4 GHz | `3554:fa09` | Observado | Apenas detecção |
| Bluetooth, `AULA-F75 5.0 KB` | `3554:fa07` | Observado | Apenas detecção |
| Bluetooth, `AULA-F75 3.0 KB` | `3554:fa08` | Médio | Apenas detecção |

O cabo do teclado de referência informa os dados abaixo, lidos do sysfs.
**Confiança: observado.**

| Dado | Valor |
|---|---|
| Fabricante | `BY Tech` |
| Produto | `Gaming Keyboard` |
| Revisão USB (`bcdDevice`) | `1100` |
| Interfaces HID | 2, com descritores de 67 e 240 bytes |

Os nomes são genéricos e não citam o F75. Sobre o `bcdDevice`, veja a
[versão de firmware](#versão-de-firmware).

A ferramenta `identidade` mostra esses dados e os descritores completos. Ela lê só o
sysfs: não abre o dispositivo, não envia nada e dispensa a regra udev.

```sh
cargo run -p gf75-core --example identidade
```

Segundo o cloudglides, o teclado só aparece na porta USB quando a chave lateral
está no modo com fio.

### O VID:PID não identifica o modelo

O mesmo `258a:010c` é usado por outros teclados. O sinowealth-kb-tool lista com
esse par o Aula F87, o Redragon K681, o Leobog Hi75 e o Xinmeng M71, entre outros.

O F75 também tem variantes. O keylux recebeu o relato de um "F75 Wired" com
`1a2c:9407`. Não há comprovação de que ele use este protocolo, portanto **não é
suportado**.

O que diferencia os modelos é a resposta de 6 bytes ao comando `0x82`. O OpenRGB
escolhe o modelo pelo último byte dela. O driver online oficial compara os 6 bytes, e
o programa oficial para Windows também, segundo a [análise estática][oem] do
cloudglides.

**Confirmado** no teclado de referência:

| Resposta | Modelo | Confiança |
|---|---|---|
| `03 00 00 00 00 cd` | F75 | Observado |

**Relatado por outras fontes**, sem teste do projeto:

| Resposta | Modelo | Fonte | Confiança |
|---|---|---|---|
| `03 00 00 00 03 5c` | Outro F75, com o ícone `AULA_F75_D` | [Driver online oficial][online] | Médio |
| `03 00 00 00 00 a4` | Aula F99 | [Driver online oficial][online] e [OpenRGB][openrgb] | Médio |
| `03 00 00 00 01 0b` | Aula F87, chamado de F87 Pro pelo OpenRGB | [Driver online oficial][online] e [OpenRGB][openrgb] | Médio |
| `03 00 00 00 01 b4`, `b5` ou `97` | GravaStar Mercury K1, K1 LITE e K1 PRO | [Driver online oficial][online] | Médio |
| final `a3` | Leobog Hi75C Pro | [OpenRGB][openrgb] | Médio |
| final `20` ou `05` | Redragon K686 Eisa Pro | [OpenRGB][openrgb] | Médio |
| final `be` | Kreo Swarm | [OpenRGB][openrgb] | Médio |
| `03 00 00 00 01 58` | Aula F99 Pro | [OpenRGB, MR !3882][openrgb-f99pro], ainda aberto | Médio |
| final `e1` | F75 só com fio | [Análise estática][oem] do cloudglides | Baixo |
| `03 00 00 00 01 91` | F75KR | [Análise estática][oem] do cloudglides | Baixo |
| `03 00 00 00 00 c6` | Aceita pelo f75-macos-app, sem indicar o modelo | [f75-macos-app][rrishi] | Baixo |
| `03 00 00 00 03 66` | Não está claro se é do F75 ou do F87 | [Aula-Manager][aulamanager] | Baixo |

O GF75 só aceita a resposta confirmada, com os 6 bytes iguais. Todas as outras são
recusadas, inclusive as das variantes do F75: nenhuma foi testada, e o layout ou os
blocos podem ser diferentes. O `03 5c` pode ser a versão ISO alemã, que a Epomaker
atende com o mesmo driver, mas isso é só uma dedução.

Os dados do sysfs, sozinhos, não bastam: o [Lingbao MK75][mk75] informa os mesmos
nomes, e o trecho publicado do descritor da interface 1 é igual ao do F75. Só o
`bcdDevice` (`2008`) e a resposta ao `0x82` podem diferenciá-lo.

### Assinatura conferida pelo GF75

A assinatura fica em [`data/devices/f75.toml`](../data/devices/f75.toml), embutida no
programa. O `0x82` só lê, mas o pedido é enviado ao teclado, por isso ele fica por
último:

1. No sysfs, sem abrir o dispositivo: VID:PID, interface 1, nomes do fabricante e do
   produto e a coleção do report `0x06` no descritor. Um dado ausente conta como
   diferente.
2. Com o dispositivo aberto, a coleção é conferida de novo, pois o nó pode ter mudado
   de dono. Nada é enviado.
3. Resposta ao `0x82`, com os 6 bytes iguais.

Se um passo falhar, os seguintes não são executados e nenhum outro comando é enviado.

O `bcdDevice` e os descritores completos identificam a **revisão**. Uma revisão fora
do arquivo não recusa o teclado, mas [limita os recursos](#revisões-testadas).

### Revisões testadas

| Revisão USB | Cor fixa, brilho e liga/desliga | Efeitos nativos | Modo direto | Testada em |
|---|---|---|---|---|
| `1100`, com os descritores do teclado de referência | Sim | [14 efeitos](#resultado-da-validação) | Sim | 2026-12-21 e 2026-12-22 |
| Qualquer outra | Sim, sem teste | Não | Não | |

O `gf75-core` impõe os limites, e não só a interface. Em uma revisão não testada:

- Só podem mudar os bytes 9, 10, 58 e 59 da configuração e 21 a 23 da paleta. O byte
  10 só aceita `0`, `1` ou o modo que já estava ativo.
- Um efeito nativo já ativo é mantido até que se aplique uma cor ou se desligue a
  iluminação. O app o trata como fora do seu controle.
- Nenhum quadro do modo direto é enviado, e a reação ao áudio não começa.
- A leitura prévia e a conferência depois da gravação continuam valendo.

#### Resultado da detecção

Conferência feita pelo mantenedor em 2026-12-23, no teclado de referência, com a
interface do app ([#54](https://github.com/vinicgobbi/gf75/issues/54)). As duas últimas
linhas usaram versões do app com `f75.toml` alterado de propósito, porque não há outro
teclado para testar.

| Teste | Resultado |
|---|---|
| Teclado de referência | Reconhecido, com a revisão `1100` como testada |
| Cor fixa, brilho, liga/desliga, efeitos nativos e reação ao áudio | Funcionaram |
| Desconectar e reconectar o cabo | A janela acompanhou |
| Dongle e Bluetooth | Só detectados, sem poder aplicar |
| Digitação | Normal |
| Revisão trocada por `9999` | Aviso de revisão não testada. Cor e brilho funcionaram; efeitos e reação ficaram desativados |
| Resposta ao `0x82` trocada por `03 00 00 00 03 5c` | Aviso de modelo não reconhecido. Nada pôde ser aplicado |

A ausência de envios pelo dongle e pelo Bluetooth é garantida pelo código e pelos testes
automáticos. O tráfego USB não foi capturado.

#### Relatar uma revisão nova

Abra uma [issue](https://github.com/vinicgobbi/gf75/issues) com o modelo comprado, o
layout (ANSI ou ISO) e o resultado deste comando, que só lê dados do sistema:

```sh
cargo run -p gf75-core --example identidade
```

Sem o código do projeto, este comando mostra ao menos a revisão. O `lsusb` escreve
`1100` como `11.00`:

```sh
lsusb -v -d 258a:010c 2>/dev/null | grep bcdDevice
```

Os testes que gravam no teclado só devem ser feitos com orientação na issue, com
backup e outro teclado à mão. São os de [gravação](#plano-de-validação), dos
[efeitos](#como-validar-um-efeito) e do [modo direto](#como-validar). A revisão só
entra em `data/devices/f75.toml`, com os recursos aprovados, depois deles.

### Versão de firmware

Pesquisa feita em 2026-12-23, sem enviar nada ao teclado
([#50](https://github.com/vinicgobbi/gf75/issues/50)).

**Não há comando confirmado para ler a versão de firmware do F75.** Os candidatos
encontrados são de outros protocolos e continuam proibidos:

| Candidato | O que se sabe | Decisão |
|---|---|---|
| `0x82` com subcomando `0x02` | O [driver online oficial][online] lê a versão com ele só no protocolo `kb_by_v3_wired`. O F75 usa o `kb_by_v2_wired`, cujo código não tem leitura de versão | **Proibido** |
| `0x81` pelo report `0x05` | É o report do bootloader. Segundo o cloudglides, só outra família de teclados o usa, e no MK75 ele falha | **Proibido** |

O `bcdDevice` é o único dado de versão que o teclado informa sem comandos:

| Teclado | `bcdDevice` | Confiança |
|---|---|---|
| F75 de referência | `1100` | Observado |
| [Lingbao MK75][mk75] | `2008` | Médio |
| Teclado não identificado com `258a:010c` | `0700` | Baixo |

- **Confirmado:** o valor lido no F75 de referência.
- **Relatado:** ele muda entre teclados com o mesmo VID:PID.
- **Hipótese:** ele muda entre versões de firmware do F75. Nenhum relato público com o
  `bcdDevice` de outro F75 foi encontrado.

Decisões:

- O app mostra o valor como **"Revisão USB"**, nunca como versão de firmware.
- Como o driver oficial não lê a versão do F75, uma captura do tráfego dele não
  ajudaria e não será feita.
- O `bcdDevice` e os descritores identificam a revisão. Se o fabricante mudar o
  firmware sem mudar nenhum dos dois, o GF75 **não perceberá**. As outras proteções
  continuam valendo: leitura prévia, trava de bytes e conferência da gravação.

### Interfaces HID

O descritor do teclado de referência tem duas interfaces. **Confiança: observado.**

| Interface | Report | Tipo | Conteúdo |
|---|---|---|---|
| 0 | sem ID | Entrada e saída | Teclado padrão e LEDs indicadores |
| 1 | `0x01`, `0x02` | Entrada | Controles de sistema e multimídia |
| 1 | `0x03` | Entrada | Canal do fabricante, 3 bytes |
| 1 | `0x04` | Entrada | Teclas, em formato de mapa de bits |
| 1 | `0x05` | Feature | 5 bytes. **Proibido** |
| 1 | `0x06` | Feature | 519 bytes, mais o ID. Usado para a iluminação |
| 1 | `0x06` | Entrada | 7 bytes, função desconhecida. Não usado |
| 1 | `0x07` | Entrada | Mouse |

A interface 1 mistura iluminação e teclas. Um programa com acesso ao hidraw dela
pode ler as teclas enviadas pelo report `0x04`. A [regra udev](../data/udev/70-gf75.rules)
libera só essa interface, e só para o usuário com a sessão ativa, mas não tem como
separar os dois canais.

## Formato das mensagens

Todas usam o feature report `0x06`, com 520 bytes. **Confiança: alto.**

| Bytes | Conteúdo |
|---|---|
| 0 | ID do report, sempre `0x06` |
| 1 | Comando |
| 2 | Subcomando |
| 3 | `0x00` |
| 4 | `0x01` |
| 5 | `0x00` |
| 6 e 7 | Tamanho dos dados, em little-endian |
| 8 em diante | Dados, com o restante preenchido com zeros |

As fontes interpretam os bytes 2 a 5 de formas diferentes: o f75-studio os
descreve como subcomando, reservado, total de pacotes e índice; o keylux, como um
endereço. Os valores enviados nos comandos deste documento são os mesmos.

O report `0x06` e o comando `0x06` são coisas diferentes. O comando `0x06` grava
cores por tecla e não faz parte do MVP.

### Leitura

1. Aguardar 100 ms desde a mensagem anterior.
2. Enviar (`SET_FEATURE`) o cabeçalho com o comando de leitura.
3. Aguardar cerca de 20 a 25 ms.
4. Receber (`GET_FEATURE`) 520 bytes.
5. Conferir se os 8 primeiros bytes repetem o pedido.
6. Conferir o tamanho e a assinatura `5a a5` do bloco, quando houver.

A leitura, portanto, também envia dados ao teclado, embora não altere a
configuração. Receber sem ter enviado o pedido retorna dados sem utilidade.

O keylux relata respostas truncadas, quase só com zeros, quando o teclado está
ocupado. Gravar um bloco assim apagaria a configuração.

No teclado de referência, uma leitura da paleta veio com o cabeçalho
`21 00 00 00 01 00 00 02`, em vez de `06 8a 00 00 01 00 00 02`. Os pedidos eram
enviados sem intervalo entre si. A causa não foi comprovada, mas o f75-studio
relata que o software oficial espera 20 ms antes de cada pedido, e o cloudglides,
que ele repete a leitura até 5 vezes. Por isso o GF75 usa um intervalo maior e
aceita até duas releituras.

### Gravação

1. Enviar (`SET_FEATURE`) o cabeçalho e o bloco completo.
2. Aguardar cerca de 400 ms, pois o firmware reaplica a iluminação depois da
   gravação.
3. Ler o bloco de novo e comparar.

## Comandos permitidos

Nenhum outro comando pode ser enviado pelo GF75.

| Função | Comando | Subcomando | Tamanho | Confiança |
|---|---|---|---|---|
| Ler assinatura do modelo | `0x82` | `0x01` | 6 | Observado |
| Ler configuração | `0x84` | `0x00` | 128 | Observado |
| Gravar configuração | `0x04` | `0x00` | 128 | Observado |
| Ler paleta | `0x8a` | `0x00` | 512 | Observado |
| Gravar paleta | `0x0a` | `0x00` | 512 | Observado |
| Quadro do [modo direto](#modo-direto) | `0x08` | `0x00` | 378 | Observado |

Cabeçalhos completos:

```
Ler assinatura      06 82 01 00 01 00 06 00
Ler configuração    06 84 00 00 01 00 80 00
Gravar configuração 06 04 00 00 01 00 80 00
Ler paleta          06 8a 00 00 01 00 00 02
Gravar paleta       06 0a 00 00 01 00 00 02
Quadro modo direto  06 08 00 00 01 00 7a 01
```

As gravações só podem mudar os bytes 9, 10, 58 e 59 da configuração, 21 a 23 da
paleta, e os ajustes e a primeira cor dos [efeitos nativos](#efeitos-nativos)
validados. O `gf75-core` recusa qualquer outra diferença antes de enviar.

O quadro do modo direto não grava nada e segue as
[regras do envio](#regras-do-envio).

## Bloco de configuração (128 bytes)

As posições são relativas ao início dos dados, sem o cabeçalho de 8 bytes.

| Posição | Conteúdo | Confiança |
|---|---|---|
| 9 | `0` para efeitos do firmware, `1` para cores por tecla | Observado, exceto o `1` |
| 10 | Efeito atual: `0` desligado, `1` cor fixa | Observado |
| 58 | Brilho da cor fixa, de `0` a `9` | Observado para `3` e `9` |
| 59 | Cor fixa: velocidade nos 4 bits altos, índice da cor nos 4 baixos | Índice observado; velocidade alto |
| 126 e 127 | Assinatura `5a a5` | Observado |

Para o efeito de número `n`, de 1 a 18, o brilho fica em `56 + 2n` e a
velocidade e cor, em `57 + 2n`.

O índice de cor vai de `0` a `6` para as entradas da paleta. O valor `7` ativa o
modo multicolorido.

Teste no teclado de referência: ao trocar pelo próprio teclado do efeito 6
(animado) para a cor fixa, com outra cor, só os bytes 10 (`06` para `01`) e 59
(`31` para `33`) mudaram. A paleta permaneceu igual.

O bloco também guarda opções sem relação com o GF75, como suspensão e função do
botão giratório. **Todos os outros bytes devem ser preservados.**

### Estados do teclado

Teste feito pelo mantenedor em 2026-12-23, no teclado de referência, pelo cabo
([#55](https://github.com/vinicgobbi/gf75/issues/55)). A troca foi feita no próprio
teclado, e a configuração foi lida com o `0x84` antes e depois. Cada ida e volta foi
repetida duas vezes, e só o byte indicado mudou.

| Estado | Como trocar | Posição | Valores | Confiança |
|---|---|---|---|---|
| Sistema | `Fn + W`, `Fn + Q` ou `Fn + E` | 27 | `0` Windows, `1` Android, `2` Mac | Observado |
| Trava da tecla Win | `Fn + Win` | 15 | `0` livre, `1` travada | Observado |
| Modo do knob | Segurar o knob por 3 a 5 s | 26 | `0` escritório (volume), `1` jogo (brilho) | Observado |
| Bateria e carga | | | **Não disponível** pelo cabo com os comandos permitidos | |

- O app mostra esses estados nos detalhes do teclado, só na revisão testada e só com um
  valor desta tabela. Eles vêm da leitura que o app já fazia.
  O mantenedor conferiu no teclado, em 2026-12-23, que a janela acompanha as trocas e
  que a digitação e a reação ao áudio continuam normais
  ([#56](https://github.com/vinicgobbi/gf75/issues/56)).
- O GF75 só pode ler esses bytes. Nenhuma gravação deles foi testada, e o `gf75-core` a
  recusa.
- O [driver online oficial][online] trata o byte 0 como o modo Mac. No teclado de
  referência, ele não mudou com `Fn + E`. O [daschinmoy21][daschinmoy-fn] relata que o
  valor `6` ali, por corrupção, desativou os atalhos com `Fn`.
- O [manual][manual] cita uma luz no knob para indicar o modo. O teclado de referência
  não tem essa luz.
- Para a bateria, o driver online oficial usa o comando `0x87`, e só a mostra sem fio.
  Ele nunca foi testado pelo projeto e **não deve ser enviado**.
- O byte 18 mudou entre os backups (`01` e `02`), sem ligação com esses estados. A
  função dele é desconhecida.
- Depois da restauração com `Fn+Esc`, o knob estava no modo jogo (`1`).

A ferramenta `estados` pede cada troca no próprio teclado e mostra o que mudou nos
blocos. Ela não grava nada e não lê os reports de entrada, que também levam as teclas.
Feche o app antes de usá-la:

```sh
cargo run -p gf75-core --example estados -- backups/ARQUIVO.txt todos
cargo run -p gf75-core --example estados -- backups/ARQUIVO.txt sistema --executar
```

## Paleta (512 bytes)

Guarda as cores usadas pelos efeitos do firmware, não as cores de cada tecla.

| Posição | Conteúdo | Confiança |
|---|---|---|
| `21n + 3c` | Vermelho, verde e azul da cor `c` do efeito `n` | Observado para `c = 0` nos efeitos validados que aceitam cor |
| 21, 22 e 23 | Primeira cor (`c = 0`) da cor fixa (`n = 1`) | Observado |
| 483 a 488 | Cópia da assinatura do modelo | Observado |
| 506 e 507 | Assinatura `5a a5` | Observado |

No teclado de referência, os bytes 0 a 482 são 23 repetições das mesmas sete cores:
vermelho, verde, azul, amarelo, magenta, ciano e branco. Isso confirma o formato
de 3 bytes por cor, mas não qual efeito usa cada grupo.

**Os bytes fora das cores alteradas devem ser preservados**, principalmente a
assinatura do modelo.

### Cor livre

Nenhuma fonte descreve um espaço reservado para uma cor livre. O GF75 usa a
primeira posição da cor fixa, que de fábrica é vermelha. Enquanto a cor livre
estiver gravada, ela ocupa o lugar do vermelho nesse efeito.

O software oficial também grava cores nessa tabela, segundo a [análise
estática][oem] do cloudglides. Não se sabe qual posição ele usa.

## Operações do MVP

Todas foram validadas no teclado de referência:

| Operação | Alteração |
|---|---|
| Definir cor | Paleta: bytes 21 a 23. Configuração: byte 9 = `0`, byte 10 = `1`, 4 bits baixos do byte 59 = `0`, pois outro índice pode estar ativo |
| Definir brilho | Configuração: byte 58, de `0` a `9` |
| Desligar | Configuração: byte 9 = `0`, byte 10 = `0` |
| Ligar | Configuração: byte 9 = `0`, byte 10 = `1` |

Definir uma cor substitui o efeito que estava ativo no teclado.

Com os LEDs desligados, a paleta é lida normalmente. Gravá-la nesse estado não foi
testado, e o cloudglides relata que o conteúdo é descartado. Por isso, os LEDs devem
ser ligados antes de gravar uma cor.

### Frequência de gravação

O cloudglides observou que alterar o efeito leva a configuração para a memória
flash em cerca de 600 ms. Como esse tipo de memória tem um número limitado de
gravações, o GF75 não deve gravar enquanto o usuário arrasta um controle, nem
regravar um estado igual ao atual.

## Efeitos nativos

> **Situação:** 14 efeitos validados no teclado de referência em 2026-12-21, para a
> issue [#20](https://github.com/vinicgobbi/gf75/issues/20). São os únicos que o app
> oferece.

São animações executadas pelo próprio firmware. Escolher uma não exige nenhum
comando novo: basta mudar o byte 10 da configuração.

### Regra das cores

Nem todo efeito aceita uma cor escolhida pelo usuário. Alguns usam um padrão de
cores próprio, definido pelo firmware.

1. Nos efeitos com **padrão próprio**, o GF75 só seleciona o efeito e, depois de
   validados, ajusta brilho e velocidade. Ele nunca altera o índice de cor nem a
   paleta.
2. Se as fontes divergirem sobre um efeito aceitar cor, ele é tratado como padrão
   próprio.
3. O `gf75-core` deve impor essa regra na gravação. Não basta esconder o controle
   na interface.

### Lista de efeitos

Os nomes são os do software oficial, segundo o [f75-studio][studio]. As duas
últimas colunas mostram o que estava gravado no teclado de referência, lido em
2026-12-21.

| Nº | Nome | Cor | Índice de cor | Velocidade |
|---|---|---|---|---|
| 2 | Respire | Aceita | 7 | 3 |
| 3 | Rainbow | **Padrão próprio** | 7 | 3 |
| 4 | Flash away | Aceita | 3 | 3 |
| 5 | Raindrops | Aceita | 7 | 3 |
| 6 | Rainbow wheel | Aceita | 2 | 3 |
| 7 | Ripples shining | Aceita | 2 | 2 |
| 8 | Stars twinkle | Aceita | 7 | 3 |
| 9 | Shadow disappear | Aceita | 7 | 3 |
| 10 | Retro snake | Aceita | 7 | 3 |
| 11 | Neon stream | Aceita | 3 | 3 |
| 12 | Reaction | Aceita | 7 | 3 |
| 13 | Sine wave | Aceita | 7 | 3 |
| 14 | Retinue scanning | Aceita | 7 | 3 |
| 15 | Rotating windmill | **Padrão próprio** | 7 | 4 |
| 16 | Colorful waterfall | **Padrão próprio** | 7 | 3 |
| 17 | Blossoming | **Padrão próprio** | 7 | 3 |
| 18 | Rotating storm | Aceita | 7 | 3 |

O brilho era `9` em todos, exceto no 15, em que era `7`.

A coluna "Cor" foi observada nos dez efeitos validados que aceitam cor. Nos demais,
tem confiança **média**: as tabelas do [f75-studio][studio-efeitos],
do [cloudglides][cloudglides-efeitos], do [Aula-Manager][aulamanager-efeitos] e do
[daschinmoy21][daschinmoy-efeitos] coincidem, mas o daschinmoy21 cita o
Aula-Manager como referência, e nenhuma relata ter testado a cor em todos os
efeitos.

O efeito 6 tem confirmação própria. Ele estava ativo na primeira leitura, com o
índice `2`, e o teclado mostrava azul em movimento, que é a cor `2` da paleta.

Ficam fora da lista:

| Nº | Motivo |
|---|---|
| 0 e 1 | Desligado e cor fixa, já suportados |
| 19 e 20 | O Aula-Manager relata que não existem |
| 21 | Cores por tecla, na issue [#21](https://github.com/vinicgobbi/gf75/issues/21) |

### Nomes no app

O app usa os nomes do Aula-Hub, do fabricante, informados pelo mantenedor em
2026-12-23, e a tradução deles. O número vem do [driver online oficial][online], que
tem os mesmos nomes em chinês. A ligação entre as duas listas é uma dedução pela
tradução, coerente com o que [apareceu no teclado](#resultado-da-validação).

| Nº | Aula-Hub | Nome em português |
|---|---|---|
| 1 | Static | Estático |
| 2 | Breathing | Respiração |
| 3 | Dream Rainbow | Arco-íris dos sonhos |
| 4 | Instant Trigger | Disparo instantâneo |
| 5 | Rain Walk | Passeio na chuva |
| 6 | Não oferece. O driver online chama de Rainbow wheel | Roda arco-íris |
| 7 | Ripple Spread | Ondas expansivas |
| 8 | Starry Sky | Céu estrelado |
| 10 | Flowing Stream | Correnteza |
| 11 | Drifting | À deriva |
| 12 | Shadow Follow | Sombra que segue |
| 13 | Sine Wave | Onda senoidal |
| 15 | Rotating Windmill | Moinho giratório |
| 16 | Colorful Waterfall | Cachoeira colorida |
| 17 | Flower Bloom | Flor desabrochando |

O Aula-Hub também não oferece o 9, o 14 e o 18, que não acenderam no teclado de
referência. O item Custom é o de cores por tecla, na issue
[#21](https://github.com/vinicgobbi/gf75/issues/21).

### Ajustes de cada efeito

Cada efeito guarda os próprios ajustes, em um par de bytes da configuração:

| Posição | Conteúdo | Confiança |
|---|---|---|
| `56 + 2n` | Brilho, de `0` a `9` | Observado para `3` e o valor original |
| `57 + 2n`, 4 bits altos | Velocidade, de `0` (mais lenta) a `4` (mais rápida) | Observado para `0` e `4` |
| `57 + 2n`, 4 bits baixos | Índice de cor: `0` a `6` da paleta, `7` multicolorido | Observado para `1` e `7` |

O software oficial também tem uma opção de direção para alguns efeitos, segundo o
f75-studio. Nenhuma fonte indica onde ela é gravada, portanto não será oferecida.

### Divergências sobre os efeitos

| Assunto | Divergência | Decisão |
|---|---|---|
| Cor nos efeitos 16 e 17 | O [aula-f75-linux-control][nithin-efeitos] diz que aceitam cor. As outras quatro tabelas dizem que não | Padrão próprio |
| Nomes | O daschinmoy21, que nomeou os efeitos pelo que viu no teclado, chama o 11 de "Sine Wave", o 13 de "Blossoming" e o 15 de "Colorful Waterfall". No software oficial, esses nomes são do 13, do 17 e do 16 | Resolvido: as animações vistas combinam com os nomes do software oficial |
| Efeitos que não acendem | O Aula-Manager relata que o 9 fica apagado, o 18 quase não acende e o 14 só acende com cor única. O daschinmoy21 também não viu luz nesses três, nem no 16 | Resolvido: o 9, o 14 e o 18 não acenderam e não serão oferecidos. O 16 acende |
| Efeitos que reagem às teclas | O Aula-Manager relata que o 4, o 7 e o 12 só acendem ao pressionar uma tecla | Resolvido: confirmado para os três. Avisar na interface |
| Numeração | O cloudglides suspeita que o número real esteja uma posição à frente do nome | Resolvido: os números correspondem aos nomes |

### Alterações previstas

| Operação | Alteração na configuração | Efeitos |
|---|---|---|
| Selecionar | Byte 9 = `0`, byte 10 = `n` | Todos os validados |
| Brilho | Byte `56 + 2n` | Todos os validados |
| Velocidade | 4 bits altos do byte `57 + 2n` | Todos os validados |
| Cor da paleta | 4 bits baixos do byte `57 + 2n` | Só os que aceitam cor |

A trava do `gf75-core` segue estas regras:

- Além dos ajustes da cor fixa, só pode mudar o par de bytes do efeito que está
  saindo ou entrando, e não a tabela inteira.
- Os 4 bits baixos dos efeitos 3, 15, 16 e 17 nunca mudam.
- O byte 10 só aceita `0`, `1` e efeitos validados. Voltar ao modo que já estava
  ativo no teclado também é permitido.
- Só a ferramenta de validação pode selecionar efeitos ainda não validados.
- Na paleta, só podem mudar os bytes 21 a 23, da cor fixa, e `21n` a `21n + 2` dos
  efeitos validados que aceitam cor.

### Cor livre nos efeitos

Para um efeito seguir a cor do sistema ou usar uma cor fora da paleta, vale o mesmo
que na cor fixa: gravar a cor na primeira posição dele (bytes `21n` a `21n + 2`) e
selecionar o índice `0`. De fábrica, essa posição é vermelha. Os efeitos 3, 15, 16 e
17 ficam fora: neles, nem a paleta muda.

Validado em 2026-12-21 nos dez efeitos que aceitam cor. Com o efeito ativo, a primeira
cor mostrou vermelho e, depois de trocada na paleta, azul e laranja. A digitação
continuou normal.

Para repetir o teste, um efeito por vez:

```sh
cargo run -p gf75-core --example efeitos -- backups/ARQUIVO.txt 6 --cor-livre --executar
```

A ferramenta seleciona a primeira cor, troca-a por azul e depois por laranja, com o
efeito ativo, e restaura a paleta e a configuração.

### Resultado da validação

Testes feitos em 2026-12-21, pelo cabo. O mantenedor observou os LEDs e a digitação,
que continuou normal em todos.

| Nº | O que apareceu | Só ao digitar | Cor |
|---|---|---|---|
| 2 | Todas as teclas pulsando | Não | Aceita |
| 3 | Todas as teclas mudando de cor de maneira uniforme | Não | Padrão próprio |
| 4 | Rastro em linha reta, na linha da tecla pressionada | Sim | Aceita |
| 5 | Chuva caindo | Não | Aceita |
| 6 | Dois pontos apagados girando em círculo, com o restante aceso | Não | Aceita |
| 7 | Onda a partir da tecla pressionada | Sim | Aceita |
| 8 | Teclas acendendo e apagando, como um pisca-pisca | Não | Aceita |
| 9 | **Não acendeu**, nem ao digitar | | Não testada |
| 10 | Faixa de luz passando linha a linha, subindo e descendo | Não | Aceita |
| 11 | Faixa apagada atravessando da esquerda para a direita | Não | Aceita |
| 12 | Cada tecla pressionada fica acesa por um tempo | Sim | Aceita |
| 13 | Onda a partir do centro | Não | Aceita |
| 14 | **Não acendeu**, nem ao digitar | | Não testada |
| 15 | Cores girando como uma roda | Não | Padrão próprio |
| 16 | Cores mudando gradualmente, de cima para baixo | Não | Padrão próprio |
| 17 | Cores mudando em círculo, a partir do meio do teclado | Não | Padrão próprio |
| 18 | **Não acendeu**, nem ao digitar | | Não testada |

Nos 14 que acenderam, o brilho `3` ficou mais fraco, a velocidade `0` ficou mais lenta
e a `4`, mais rápida. Nos dez que aceitam cor, o índice `1` mostrou só verde e o `7`,
várias cores.

O 9, o 14 e o 18 foram testados só com os ajustes já gravados, em modo multicolorido.
O Aula-Manager relata que o 14 acende com cor única, o que não foi testado.

### Como validar um efeito

Exige autorização do mantenedor, backup recente e outro teclado à mão. Um efeito
por vez, com leitura de conferência após cada gravação:

1. Selecionar o efeito, mudando só os bytes 9 e 10. Começar pelo 6, que já foi
   visto funcionando no teclado de referência.
2. Observar o teclado parado e durante a digitação. Anotar se acende, se reage às
   teclas, como é a animação e se a digitação continua normal.
3. Mudar o brilho e a velocidade.
4. Só nos efeitos que aceitam cor, trocar o índice de cor.
5. Restaurar o backup.

A ferramenta `efeitos` executa esses passos, faz as perguntas e salva as respostas
em `backups/`. O teclado precisa estar com a cor fixa e no estado do backup. Sem
`--executar`, ela só mostra o que seria gravado:

```sh
cargo run -p gf75-core --example efeitos -- backups/ARQUIVO.txt todos
cargo run -p gf75-core --example efeitos -- backups/ARQUIVO.txt 6 --executar
```

Ao fim de cada efeito, ou ao responder `q`, ela restaura e confere o estado
original. Se houver falha de comunicação, ela para sem gravar mais nada, e a
restauração é feita com a ferramenta `validar`.

Um efeito que não acender é registrado como não suportado, sem tentar outros
valores nele. Os critérios de [quando interromper](#quando-interromper) também
valem aqui.

## Modo direto

> **Situação:** validado no teclado de referência em 2026-12-22, pelo cabo, na
> issue [#36](https://github.com/vinicgobbi/gf75/issues/36).

O comando `0x08` envia uma cor por LED, em tempo real, sem gravar na memória do
teclado. É a base da reação ao áudio, na issue
[#22](https://github.com/vinicgobbi/gf75/issues/22).

| Item | Valor | Confiança |
|---|---|---|
| Dados | 126 posições de 3 bytes, RGB intercalado, sem lacunas | Observado |
| Ativação | Nenhuma: o primeiro quadro já substitui o efeito nativo, inclusive na cor fixa | Observado |
| Cores por tecla | Cada posição tem a própria cor, sem o modo por tecla | Observado |
| Persistência | Só enquanto chegam quadros. Cerca de 2 s depois do último, o firmware volta ao efeito configurado | Observado |
| Gravação | Nenhuma: configuração e paleta ficam iguais, e o teclado volta ao efeito salvo ao ser reconectado | Observado |
| Uso no software oficial | Modos que reagem à música, a ~21,5 quadros por segundo | Alto (keylux) |
| Limite de taxa | A 25 quadros por segundo, teclas perdidas ou repetidas; mais rápido, o teclado para de digitar até ser reconectado | Médio (keylux) |

As posições seguem as colunas da matriz do teclado, de 6 posições cada, como
relata o keylux: só as 90 primeiras têm teclas. O mapa está no
[formato do layout](layout.md#mapa-de-leds-do-f75), validado na issue
[#38](https://github.com/vinicgobbi/gf75/issues/38).

### Divergências sobre o modo direto

| Assunto | Divergência | Decisão |
|---|---|---|
| Ativação | O keylux diz que as cores só aparecem no modo por tecla (byte 9 = `1`, byte 10 = `0x15`), o que exigiria gravar a configuração. O cloudglides envia três feature reports antes dos quadros | Resolvido: nenhum dos dois é necessário. Os quadros funcionam na cor fixa |
| Reports `0x39` e `0x3c` | Usados pelo cloudglides para ativar e desativar. Não existem no descritor do teclado de referência, e o próprio cloudglides diz que o software oficial não os usa | **Proibidos** |
| Quadro no modo de cor fixa | O keylux relata que um arco-íris saiu como uma cor única | Resolvido: duas cores apareceram, cada uma em uma parte do teclado |
| Heartbeat | O cloudglides relata que quadros a cada 400 ms não mantêm o modo | Resolvido: 1600 ms mantiveram, e 3200 ms não |

### Regras do envio

O `gf75-core` impõe estas regras, sem forma de contorná-las:

- Nunca mais de 20 quadros por segundo. O padrão é 15. Um quadro pedido antes da
  hora espera o intervalo.
- Um quadro igual ao anterior não é reenviado, exceto a cada 500 ms, bem abaixo
  dos cerca de 2 s em que o teclado volta ao efeito nativo.
- Para devolver o efeito nativo, basta parar de enviar. Nada precisa ser gravado.
- Depois de uma falha de comunicação, nada é gravado, e o próximo quadro é
  enviado mesmo que igual ao anterior.
- Nenhuma gravação de configuração ou paleta durante o envio, nem nos 3 s depois
  do último quadro, enquanto o teclado pode não ter voltado ao efeito nativo. O
  keylux relata que a gravação faz o firmware repintar os LEDs centenas de
  milissegundos depois.

A ferramenta `direto` alterna entre duas cores quase iguais nos passos de uma cor
só, para que cada quadro seja enviado no ritmo do teste.

### Como validar

Exige autorização do mantenedor, backup recente e outro teclado à mão. O teclado
precisa estar com a cor fixa e no estado do backup. A ferramenta `direto` nunca
grava a configuração nem a paleta. Depois de cada passo, ela espera o teclado
voltar ao efeito nativo, relê os dois blocos e para se algum diferir do backup.

| Passo | O que faz |
|---|---|
| `quadro` | Um quadro de uma cor, medindo pelo Enter o tempo até voltar ao efeito nativo; depois, metade das posições em vermelho e metade em verde |
| `sequencia` | 5 s a 10 quadros por segundo, e para. Mede pelo Enter o tempo até voltar ao efeito nativo |
| `heartbeat` | Intervalos de 100 a 3200 ms entre quadros, até a cor não se manter |
| `digitacao` | Cores em movimento a 10, 15 e 20 quadros por segundo, por 60 s cada, conferindo frases digitadas no próprio F75. Linhas vazias só contam quando chegam menos de 50 ms após a anterior, o que indica Enter repetido pelo teclado |
| `cabo` | Envio contínuo enquanto o cabo é desconectado; depois da reconexão, confere o estado |

Sem `--executar`, ela só mostra o que seria enviado:

```sh
cargo run -p gf75-core --example direto -- backups/ARQUIVO.txt todos
cargo run -p gf75-core --example direto -- backups/ARQUIVO.txt quadro --executar
```

As respostas ficam em `backups/`. Se a cor não aparecer no passo `sequencia`, a
ferramenta para: o comando não age sem o modo por tecla. Ela também para diante de
qualquer falha na digitação, antes de aumentar a taxa. Os critérios de
[quando interromper](#quando-interromper) também valem aqui.

### Resultado

Testes feitos em 2026-12-22, pelo cabo, com a cor fixa ativa. Depois de cada passo,
a configuração e a paleta foram relidas e estavam iguais ao backup.

| Teste | Resultado |
|---|---|
| Um quadro de uma cor | As teclas mudaram de cor e voltaram ao efeito nativo em 2456 ms, medidos pelo Enter |
| Metade das posições em cada cor | Duas cores, cada uma em uma parte do teclado |
| 5 s a 10 quadros por segundo | Cor estável. Voltou ao efeito nativo em 2282 ms depois do último quadro |
| Intervalo entre quadros | 100 a 1600 ms mantiveram a cor; 3200 ms, não |
| Digitação a 10, 15 e 20 quadros por segundo, 60 s cada | 4 frases certas em cada taxa, sem teclas perdidas nem repetidas |
| Desconectar o cabo durante o envio | O envio falhou com `ENODEV`. Ao reconectar, o teclado voltou no efeito nativo, com a mesma cor e brilho |

Os tempos medidos pelo Enter incluem a reação de quem observa, de algumas centenas
de milissegundos.

Na primeira rodada, linhas vazias na digitação pareciam teclas repetidas. Eram
Enters extras, porque a ferramenta não confirmava a frase certa. Ela foi corrigida
antes da segunda rodada, que não teve linhas vazias.

Não foram testados:

- Envio por mais de 60 s seguidos
- Taxas acima de 20 quadros por segundo
- Outros efeitos nativos além da cor fixa, e os LEDs desligados

## Divergências entre as fontes

| Assunto | Divergência | Decisão |
|---|---|---|
| Posição do brilho | f75-studio, f75-macos-app e aula-f75-linux-control usam o byte 58 para a cor fixa. O cloudglides e o Aula-Manager usam uma tabela a partir do byte 64 | Resolvido: 58. Parte da diferença pode vir de contar os 8 bytes do cabeçalho |
| Conteúdo do comando `0x0a` | O cloudglides descreve uma cor por tecla, com 4 bytes cada. O keylux descreve uma cor única para o teclado. O daschinmoy21 e o aula-f75-linux-control descrevem a paleta dos efeitos, com 3 bytes por cor | Resolvido: paleta |
| Alcance da cor | O aula-f75-linux-control altera só a cor do efeito em uso. O daschinmoy21 altera as 98 posições da paleta | Resolvido: alterar os bytes 21 a 23 muda todas as teclas |
| Paleta com os LEDs desligados | O cloudglides relata que o conteúdo gravado com o efeito `0` é descartado e lido como zeros | A leitura não veio zerada. Gravação não testada: ligar antes de gravar a cor |
| Ligar e desligar | As fontes usam o efeito `0`. Brilho `0` seria uma alternativa, sem teste relatado | Resolvido: o efeito `0` apaga todos os LEDs |

## O que é proibido

### Report `0x05`: bootloader

O sinowealth-kb-tool usa o report `0x05` da interface 1 para colocar teclados
dessa família em modo de gravação de firmware, e lista o F75 como compatível. O
mesmo report existe no descritor do teclado de referência.

O GF75 não deve enviar nem solicitar esse report em nenhuma circunstância.

### Comandos fora do escopo

| Comando | Função relatada | Motivo |
|---|---|---|
| `0x03` | Gravar mapa de teclas | Pode deixar o teclado sem digitar corretamente |
| `0x05` | Gravar macros | Fora do escopo |
| `0x06` | Gravar cores por tecla | Fora do MVP |
| `0x0b`, `0x0d` | Tela e animações | Não se aplicam ao F75 |
| `0x11` | Restaurar os padrões de fábrica, segundo o driver online oficial | Apaga a configuração |
| `0x82` com subcomando `0x02` | Ler a versão de firmware em outro protocolo | Sem uso conhecido no F75 |
| Demais valores | Desconhecida | O keylux relata que alguns comandos de leitura devolvem partes do firmware, e os de gravação correspondentes poderiam alterá-lo |

### Dongle 2.4 GHz

O dongle usa outro protocolo, com mensagens de 20 bytes no report `0x13`. Há
projetos que controlam a iluminação por ele, mas o risco relatado é alto:

- O [keylux][keylux] gravou pelo dongle um bloco de configuração montado para o
  cabo. O teclado parou de digitar e só voltou após a regravação do firmware.
- Os blocos dos dois modos são parecidos, mas não idênticos: o projeto encontrou
  8 bytes diferentes entre os 128.

Sem comprovação própria de que é seguro, o GF75 não envia nada pelo dongle, nem
mesmo consultas. A presença do receptor também não prova que o teclado está ligado.
A reavaliação está na issue [#23](https://github.com/vinicgobbi/gf75/issues/23).

#### O que o dongle poderia informar

**Confiança: hipótese.** A tabela reúne o que as fontes relatam. Nada disso foi testado
neste projeto, e a lista não autoriza nenhum envio. Toda consulta exige **enviar** um
pacote de 20 bytes; não há leitura que dependa só de escutar.

| Dado | Consulta | Relato |
|---|---|---|
| Teclado ligado ao dongle | `0x07` | Um byte; `0` indica que não está conectado. [Análise do driver oficial][oem] e [f75-studio][studio] concordam |
| Assinatura do modelo | `0x05` | 6 bytes. O [f75-macos-app][rrishi] confere essa resposta antes de usar a iluminação |
| Bateria | `0x4a` | Percentual e indicadores; `0x10` indica alimentação pelo USB. Veja as divergências abaixo |
| Bloco de configuração | `0x44` | 128 bytes em 10 pacotes. A posição dos [estados do teclado](#estados-do-teclado) só foi confirmada pelo cabo |
| Paleta | `0x49` | Mesmo conteúdo do cabo, segundo a análise do driver oficial |
| Teclas, cores por tecla e macros | `0x41`, `0x42`, `0x43` | Sem uso previsto no GF75 |

As fontes divergem sobre a bateria. O [f75-macos-app][rrishi-dongle] relata uma resposta
válida em um F75, e há medições semelhantes em um F99 Pro. Já as análises do driver
oficial chamam o `0x4a` de perfil interno. O formato do pedido também varia: o
f75-macos-app envia `0` no total de pacotes, e o driver oficial, `1`.

Riscos conhecidos, além do incidente acima:

- A leitura e a gravação do mesmo dado diferem em um só bit: `0x44` lê a configuração,
  e `0x04` grava. O `0x06` reseta o teclado.
- O `0x05` da tabela é um comando dentro do report `0x13`. Não é o
  [report `0x05` do cabo](#report-0x05-bootloader), que continua proibido.
- A interface do report `0x13` também transmite as teclas digitadas.

O incidente relatado foi com uma gravação. As fontes consultadas não relatam dano por
leitura, o que não prova que ela seja segura.

#### O que foi observado

**Confiança: observado**, em 2026-12-23, com o dongle do teclado de referência. Os dados
vieram do sysfs, sem abrir o dispositivo.

| Dado | Valor |
|---|---|
| Fabricante | `Compx` |
| Produto | `2.4G Wireless Receiver` |
| Revisão USB (`bcdDevice`) | `2008` |
| Interfaces HID | 2, com descritores de 77 e 218 bytes |
| Interface 1 | Report `0x13` de entrada e saída, com 19 bytes além do número |
| Bateria no Linux | Não aparece em `/sys/class/power_supply` |

O Aula-Hub não reconheceu o teclado pelo dongle. O registro do Chrome mostra sete
tentativas de abrir a interface 1, todas recusadas com `FILE_ERROR_ACCESS_DENIED`: no
Linux, só o root acessa o dongle, e a regra udev do GF75 libera apenas o cabo. Isso
explica a falha sem indicar defeito. Não se sabe se ele funcionaria com o acesso
liberado.

A regra udev não deve ser ampliada para esse teste: com acesso, o Aula-Hub também
poderia gravar pelo dongle.

### Bluetooth

O f75-studio relata que as respostas chegam incompletas por Bluetooth e que o
tráfego de configuração atrapalha a digitação. Segundo ele, o software oficial
também não oferece esse modo. O GF75 apenas detecta a conexão.

## Plano de validação

Só avançar para o passo seguinte se o anterior tiver o resultado esperado.

### Leitura ([#4](https://github.com/vinicgobbi/gf75/issues/4))

1. Ler a assinatura do modelo e comparar com os valores conhecidos.
2. Ler a configuração e a paleta duas vezes e comparar.
3. Conferir se efeito e brilho correspondem ao que o teclado mostra.
4. Salvar um backup local dos dois blocos.

A ferramenta `probe` executa esses passos. Sem argumentos, ela só mostra o que
seria enviado:

```sh
cargo run -p gf75-core --example probe
cargo run -p gf75-core --example probe -- --executar
```

O backup fica em `backups/`, que o git ignora.

### Gravação ([#5](https://github.com/vinicgobbi/gf75/issues/5))

Exige autorização do mantenedor e outro teclado à mão.

1. Regravar a configuração lida, sem alterações, reler e testar a digitação.
2. Alterar o brilho.
3. Regravar a paleta sem alterações e, depois, alterar a cor.
4. Desligar e ligar.
5. Desconectar e reconectar o cabo e conferir o estado.
6. Restaurar o backup.

A ferramenta `validar` executa um passo por vez. Sem `--executar`, ela só mostra o
que seria gravado:

```sh
cargo run -p gf75-core --example validar -- brilho backups/ARQUIVO.txt
cargo run -p gf75-core --example validar -- brilho backups/ARQUIVO.txt --executar
cargo run -p gf75-core --example validar -- restaurar backups/ARQUIVO.txt --executar
```

Cada passo exige que o teclado esteja no estado do backup.

### Resultado

Testes feitos em 2026-12-21, pelo cabo. Toda gravação foi conferida por leitura. O
mantenedor conferiu a digitação e o resultado visual das mudanças de brilho, de cor e
de liga/desliga.

| Teste | Resultado |
|---|---|
| Regravar a configuração sem alterações | Conteúdo mantido |
| Brilho de 9 para 3 | Cor mais fraca |
| Regravar a paleta sem alterações | Conteúdo mantido |
| Cor `#3584E4` | Azul em todas as teclas |
| Restaurar a paleta e a configuração | Estado original recuperado |
| Desligar e ligar | LEDs apagaram e voltaram com a mesma cor e brilho |
| Trocar uma cor livre por outra, gravando só a paleta | Todas as teclas mudaram na hora |
| Definir uma cor livre com os LEDs desligados, ligando-os antes da paleta | LEDs voltaram na cor nova |
| Desconectar o cabo por alguns segundos | O teclado desligou e voltou com a cor gravada |

Depois de adotado o intervalo entre as mensagens, nenhuma resposta veio malformada.

Não foram testados:

- Efeito da restauração por `Fn+Esc` sobre macros e remapeamentos
- Gravação da paleta com os LEDs desligados
- Persistência após um longo período sem energia
- Outros teclados F75

### Quando interromper

- Assinatura do modelo ou assinatura `5a a5` diferente do esperado
- Resposta truncada ou com cabeçalho diferente do pedido, após as releituras
- Leitura posterior diferente do que foi gravado
- Qualquer alteração na digitação

### Recuperação

A primeira tentativa deve ser restaurar o backup. Se não bastar, segurar `Fn+Esc`
volta o teclado à configuração de fábrica. Quem faz isso é o próprio teclado, sem
nenhum comando do computador.

| Ponto | Situação |
|---|---|
| O atalho restaura a configuração | **Observado** em 2026-12-23, pelo mantenedor. A cor e o efeito puderam ser aplicados de novo |
| Tempo | O [manual oficial][manual] indica 3 s. O cloudglides relata 5 s |
| Macros e remapeamentos | Hipótese: são apagados. O teclado testado não tinha macros |

O GF75 não envia o comando `0x11`, que teria o mesmo efeito segundo o driver online
oficial. Veja os [comandos fora do escopo](#comandos-fora-do-escopo).

Se restar dúvida após a leitura, a alternativa é capturar o software oficial em
uma máquina virtual, sem aceitar nenhuma atualização de firmware.

[keylux]: https://github.com/SibteProf/keylux/blob/f2411f9591dac8ba8856f522e62914a69b053963/docs/PROTOCOL.md
[studio]: https://github.com/trenbolone1122/aula-f75-linux/blob/4f7cebe04ad6a70345e7d1df72c1ce17786c14c4/docs/PROTOCOL.md
[cloudglides]: https://github.com/cloudglides/aula-f75-linux/blob/3387dcc7e3bc76c29b75519e728daadc3cd482a3/docs/PROTOCOL.md
[daschinmoy]: https://github.com/daschinmoy21/aula-f75-linux/blob/45f2b037aa2ac432b1fc0dd2e432112be5d735c6/docs/effect-colours.md
[nithin]: https://github.com/Nithin1777/aula-f75-linux-control/blob/58215bcebaf82547f145b42c581a3d620234467f/aula_f75/hid_protocol.py
[rrishi]: https://github.com/rrishi0309/f75-macos-app/blob/c03b8d99a799bee0c55f404d904cb67eec8ac7c1/Sources/F75/LightingHardware.swift
[rrishi-dongle]: https://github.com/rrishi0309/f75-macos-app/blob/c03b8d99a799bee0c55f404d904cb67eec8ac7c1/Sources/F75/Receiver.swift
[daschinmoy-fn]: https://github.com/daschinmoy21/aula-f75-linux/blob/45f2b037aa2ac432b1fc0dd2e432112be5d735c6/docs/fn-layer-fix.md
[oem]: https://github.com/cloudglides/aula-f75-linux/blob/3387dcc7e3bc76c29b75519e728daadc3cd482a3/docs/PERKEY-AND-DONGLE-NOTES.md
[aulamanager]: https://github.com/free-soldier28/Aula-Manager/blob/b98c0afad7ae57bbd4f073230c1ee1cb87006318/docs/PROTOCOL.md
[online]: https://aulaiso.aulastar.com/
[manual]: https://epomaker.com/cdn/shop/files/AULA_F75_Manual_56297d8c-b7f5-4fdf-aa17-c3e997b92a85.pdf
[mk75]: https://github.com/sazedur-siam/web-driver-mk75/issues/4
[openrgb]: https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/a4d6ce27d8c031390cefa133e18d0257e3b898f2/Controllers/SinowealthController/SinowealthKeyboard10cController/SinowealthKeyboard10cDevices.cpp
[openrgb-f99pro]: https://gitlab.com/CalcProgrammer1/OpenRGB/-/merge_requests/3882
[skt]: https://github.com/carlossless/sinowealth-kb-tool/blob/8290646f382900d77cdbecd139e9669f07fd5d96/src/device_spec.rs
[studio-efeitos]: https://github.com/trenbolone1122/aula-f75-linux/blob/4f7cebe04ad6a70345e7d1df72c1ce17786c14c4/src/protocol.rs
[cloudglides-efeitos]: https://github.com/cloudglides/aula-f75-linux/blob/3387dcc7e3bc76c29b75519e728daadc3cd482a3/web/src/lib/protocol.ts
[aulamanager-efeitos]: https://github.com/free-soldier28/Aula-Manager/blob/b98c0afad7ae57bbd4f073230c1ee1cb87006318/src/Aula.Core/Models/EffectLibrary.cs
[daschinmoy-efeitos]: https://github.com/daschinmoy21/aula-f75-linux/blob/45f2b037aa2ac432b1fc0dd2e432112be5d735c6/src/types.rs
[nithin-efeitos]: https://github.com/Nithin1777/aula-f75-linux-control/blob/58215bcebaf82547f145b42c581a3d620234467f/aula_f75/layout.py
