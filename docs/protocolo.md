# Protocolo de iluminação do F75

Este documento reúne o que se sabe sobre o protocolo usado para controlar a
iluminação do Epomaker x Aula F75 pelo cabo USB. Ele define o que o gf75 pode
enviar ao teclado.

> **Situação:** levantado a partir de fontes públicas e validado no teclado de
> referência em 2026-12-21, pelo cabo USB: leitura
> ([#4](https://github.com/vinicgobbi/gf75/issues/4)) e gravação
> ([#5](https://github.com/vinicgobbi/gf75/issues/5)). Só um teclado foi testado.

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

| Modo | VID:PID | Confiança | Suporte no gf75 |
|---|---|---|---|
| Cabo USB | `258a:010c` | Observado | Iluminação |
| Dongle 2.4 GHz | `3554:fa09` | Observado | Apenas detecção |
| Bluetooth, `AULA-F75 5.0 KB` | `3554:fa07` | Observado | Apenas detecção |
| Bluetooth, `AULA-F75 3.0 KB` | `3554:fa08` | Médio | Apenas detecção |

No teclado de referência, o cabo aparece como `BY Tech Gaming Keyboard`, com
`bcdDevice` igual a `1100`.

Segundo o cloudglides, o teclado só aparece na porta USB quando a chave lateral
está no modo com fio.

### O VID:PID não identifica o modelo

O mesmo `258a:010c` é usado por outros teclados. O sinowealth-kb-tool lista com
esse par o Aula F87, o Redragon K681, o Leobog Hi75 e o Xinmeng M71, entre outros.

O F75 também tem variantes. O keylux recebeu o relato de um "F75 Wired" com
`1a2c:9407`. Não há comprovação de que ele use este protocolo, portanto **não é
suportado**.

Para diferenciar os modelos, o f75-macos-app lê uma assinatura de 6 bytes com o
comando `0x82` e aceita apenas estes valores:

| Assinatura | Significado | Confiança |
|---|---|---|
| `03 00 00 00 00 cd` | F75 padrão | Observado |
| `03 00 00 00 00 c6` | Aceita pela fonte, sem indicar o modelo | Baixo |

Não há comprovação de que os outros modelos com `258a:010c` respondam com valores
diferentes. O gf75 só deve aceitar a assinatura confirmada no teclado de
referência.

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
que ele repete a leitura até 5 vezes. Por isso o gf75 usa um intervalo maior e
aceita até duas releituras.

### Gravação

1. Enviar (`SET_FEATURE`) o cabeçalho e o bloco completo.
2. Aguardar cerca de 400 ms, pois o firmware reaplica a iluminação depois da
   gravação.
3. Ler o bloco de novo e comparar.

## Comandos permitidos

Nenhum outro comando pode ser enviado pelo gf75.

| Função | Comando | Subcomando | Tamanho | Confiança |
|---|---|---|---|---|
| Ler assinatura do modelo | `0x82` | `0x01` | 6 | Observado |
| Ler configuração | `0x84` | `0x00` | 128 | Observado |
| Gravar configuração | `0x04` | `0x00` | 128 | Observado |
| Ler paleta | `0x8a` | `0x00` | 512 | Observado |
| Gravar paleta | `0x0a` | `0x00` | 512 | Observado |

Cabeçalhos completos:

```
Ler assinatura      06 82 01 00 01 00 06 00
Ler configuração    06 84 00 00 01 00 80 00
Gravar configuração 06 04 00 00 01 00 80 00
Ler paleta          06 8a 00 00 01 00 00 02
Gravar paleta       06 0a 00 00 01 00 00 02
```

As gravações só podem mudar os bytes 9, 10, 58 e 59 da configuração e 21 a 23 da
paleta. O `gf75-core` recusa qualquer outra diferença antes de enviar.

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

O bloco também guarda opções sem relação com o gf75, como suspensão e função do
botão giratório. **Todos os outros bytes devem ser preservados.**

## Paleta (512 bytes)

Guarda as cores usadas pelos efeitos do firmware, não as cores de cada tecla.

| Posição | Conteúdo | Confiança |
|---|---|---|
| `21n + 3c` | Vermelho, verde e azul da cor `c` do efeito `n` | Médio |
| 21, 22 e 23 | Primeira cor (`c = 0`) da cor fixa (`n = 1`) | Observado |
| 483 a 488 | Cópia da assinatura do modelo | Observado |
| 506 e 507 | Assinatura `5a a5` | Observado |

No teclado de referência, os bytes 0 a 482 são 23 repetições das mesmas sete cores:
vermelho, verde, azul, amarelo, magenta, ciano e branco. Isso confirma o formato
de 3 bytes por cor, mas não qual efeito usa cada grupo.

**Os bytes fora das cores alteradas devem ser preservados**, principalmente a
assinatura do modelo.

### Cor livre

Nenhuma fonte descreve um espaço reservado para uma cor livre. O gf75 usa a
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
gravações, o gf75 não deve gravar enquanto o usuário arrasta um controle, nem
regravar um estado igual ao atual.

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

O gf75 não deve enviar nem solicitar esse report em nenhuma circunstância.

### Comandos fora do escopo

| Comando | Função relatada | Motivo |
|---|---|---|
| `0x03` | Gravar mapa de teclas | Pode deixar o teclado sem digitar corretamente |
| `0x05` | Gravar macros | Fora do escopo |
| `0x06` | Gravar cores por tecla | Fora do MVP |
| `0x08` | Cores em tempo real | Fora do MVP. Envio rápido demais causa perda de teclas |
| `0x0b`, `0x0d` | Tela e animações | Não se aplicam ao F75 |
| `0x11` | Reiniciar | Efeito não avaliado |
| Demais valores | Desconhecida | O keylux relata que alguns comandos de leitura devolvem partes do firmware, e os de gravação correspondentes poderiam alterá-lo |

### Dongle 2.4 GHz

O dongle usa outro protocolo, com mensagens de 20 bytes no report `0x13`. Há
projetos que controlam a iluminação por ele, mas o risco relatado é alto:

- O [keylux][keylux] gravou pelo dongle um bloco de configuração montado para o
  cabo. O teclado parou de digitar e só voltou após a regravação do firmware.
- Os blocos dos dois modos são parecidos, mas não idênticos: o projeto encontrou
  8 bytes diferentes entre os 128.

Sem comprovação própria de que é seguro, o gf75 não envia nada pelo dongle, nem
mesmo consultas. A presença do receptor também não prova que o teclado está ligado.
A reavaliação está na issue [#23](https://github.com/vinicgobbi/gf75/issues/23).

### Bluetooth

O f75-studio relata que as respostas chegam incompletas por Bluetooth e que o
tráfego de configuração atrapalha a digitação. Segundo ele, o software oficial
também não oferece esse modo. O gf75 apenas detecta a conexão.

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

Cada passo exige que o teclado esteja no estado do backup. O `gf75-core` recusa
qualquer gravação que mude bytes diferentes de 9, 10, 58 e 59 da configuração ou
21 a 23 da paleta.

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

- Restauração de fábrica por `Fn+Esc`
- Gravação da paleta com os LEDs desligados
- Persistência após um longo período sem energia
- Outros teclados F75

### Quando interromper

- Assinatura do modelo ou assinatura `5a a5` diferente do esperado
- Resposta truncada ou com cabeçalho diferente do pedido, após as releituras
- Leitura posterior diferente do que foi gravado
- Qualquer alteração na digitação

### Recuperação

A primeira tentativa deve ser restaurar o backup. O cloudglides relata que
segurar `Fn+Esc` por cerca de 5 segundos restaura os padrões de fábrica. Isso não
foi testado pelo projeto e pode apagar remapeamentos e macros.

Se restar dúvida após a leitura, a alternativa é capturar o software oficial em
uma máquina virtual, sem aceitar nenhuma atualização de firmware.

[keylux]: https://github.com/SibteProf/keylux/blob/f2411f9591dac8ba8856f522e62914a69b053963/docs/PROTOCOL.md
[studio]: https://github.com/trenbolone1122/aula-f75-linux/blob/4f7cebe04ad6a70345e7d1df72c1ce17786c14c4/docs/PROTOCOL.md
[cloudglides]: https://github.com/cloudglides/aula-f75-linux/blob/3387dcc7e3bc76c29b75519e728daadc3cd482a3/docs/PROTOCOL.md
[daschinmoy]: https://github.com/daschinmoy21/aula-f75-linux/blob/45f2b037aa2ac432b1fc0dd2e432112be5d735c6/docs/effect-colours.md
[nithin]: https://github.com/Nithin1777/aula-f75-linux-control/blob/58215bcebaf82547f145b42c581a3d620234467f/aula_f75/hid_protocol.py
[rrishi]: https://github.com/rrishi0309/f75-macos-app/blob/c03b8d99a799bee0c55f404d904cb67eec8ac7c1/Sources/F75/LightingHardware.swift
[oem]: https://github.com/cloudglides/aula-f75-linux/blob/3387dcc7e3bc76c29b75519e728daadc3cd482a3/docs/PERKEY-AND-DONGLE-NOTES.md
[aulamanager]: https://github.com/free-soldier28/Aula-Manager/blob/b98c0afad7ae57bbd4f073230c1ee1cb87006318/docs/PROTOCOL.md
[skt]: https://github.com/carlossless/sinowealth-kb-tool/blob/8290646f382900d77cdbecd139e9669f07fd5d96/src/device_spec.rs
