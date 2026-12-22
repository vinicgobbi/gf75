# Formato do layout

O layout descreve a posição e o tamanho de cada tecla, para a prévia do teclado
na interface. Ele fica em `data/layouts/`, em TOML, e é embutido no programa.
Nada do layout é enviado ao teclado.

O do F75 está em [`data/layouts/f75.toml`](../data/layouts/f75.toml). As teclas
seguem o mapa do OpenRGB (`aula_f75_layout`). As posições e o knob foram
conferidos por comparação com o teclado de referência, sem medição com régua.

## Unidade

As medidas são em **u**, a largura de uma tecla comum (19,05 mm). O ponto
`(0, 0)` é o canto superior esquerdo da área das teclas. `x` cresce para a
direita e `y`, para baixo.

## Campos

```toml
format = 1                  # versão do formato
id = "aula-f75"
name = "Epomaker x Aula F75"

[case]
width = 16.0                # área das teclas e do knob
height = 6.25
padding = 0.5               # borda do gabinete em volta dessa área (opcional)
radius = 0.4                # arredondamento dos cantos (opcional)

[[row]]
y = 0.0
keys = [
  { id = "esc", label = "Esc" },
  { id = "f1", label = "F1", gap = 0.5 },
]

[[knob]]
id = "knob"
x = 15.25                   # centro
y = 0.5
diameter = 1.0
```

### Teclas

Cada `[[row]]` tem a altura `y` e a lista de teclas, da esquerda para a direita.
Cada tecla começa onde a anterior termina, a menos que tenha `x` ou `gap`.

| Campo | Obrigatório | Padrão | Significado |
|---|---|---|---|
| `id` | sim | | Nome estável: só `a-z`, `0-9` e `_` |
| `label` | não | vazio | Texto impresso na tecla |
| `w` | não | `1.0` | Largura |
| `h` | não | `1.0` | Altura |
| `x` | não | fim da anterior | Posição absoluta |
| `gap` | não | `0.0` | Espaço antes da tecla |
| `led` | não | ausente | Posição da tecla no quadro do [modo direto](protocolo.md#modo-direto), de 0 a 125 |

O `id` é o que liga a tecla à prévia e, nas próximas etapas, às cores por tecla e
aos efeitos. Ele não deve mudar depois de publicado.

O `led` liga a tecla à cor que o GF75 envia para ela pelo modo direto. Ele fica
ausente nas teclas sem LED, e o knob não tem.

### Mapa de LEDs do F75

Mapeado e conferido no teclado de referência em 2026-12-22, na issue
[#38](https://github.com/vinicgobbi/gf75/issues/38). A posição segue as colunas
da matriz do teclado, de 6 posições cada: `led = 6 × coluna + fileira`. Das 126
posições do quadro, só as 90 primeiras (15 colunas) têm teclas, e 10 delas ficam
vagas.

| Coluna | Fileira 0 | 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|---|
| 0 | Esc | \` | Tab | Caps | Shift esq. | Ctrl esq. |
| 1 | | 1 | Q | A | Z | Win |
| 2 | F1 | 2 | W | S | X | Alt |
| 3 | F2 | 3 | E | D | C | |
| 4 | F3 | 4 | R | F | V | |
| 5 | F4 | 5 | T | G | B | Espaço |
| 6 | F5 | 6 | Y | H | N | |
| 7 | F6 | 7 | U | J | M | |
| 8 | F7 | 8 | I | K | , | Fn |
| 9 | F8 | 9 | O | L | . | Ctrl dir. |
| 10 | F9 | 0 | P | ; | / | |
| 11 | F10 | - | [ | ' | Shift dir. | |
| 12 | F11 | = | ] | | | ← |
| 13 | F12 | Backspace | \\ | Enter | ↑ | ↓ |
| 14 | | Del | PgUp | PgDn | End | → |

Para refazer o mapa, um LED por vez, e depois conferir pintando o teclado por
fileira e em gradiente:

```sh
cargo run -p gf75-core --example leds -- backups/ARQUIVO.txt varrer --executar
cargo run -p gf75-core --example leds -- backups/ARQUIVO.txt conferir backups/leds-XXXX.txt --executar
```

A ferramenta nunca grava a configuração nem a paleta, e sem `--executar` só mostra
o que seria enviado. As respostas ficam em `backups/`, e a varredura pode ser
retomada passando o mapa incompleto no lugar do `conferir`.

### Knob

`x` e `y` indicam o centro do knob, e `diameter`, o diâmetro.

## Validação

O layout é recusado quando:

- o `format` não é suportado;
- há um campo desconhecido;
- um `id` é vazio, tem caracteres fora de `a-z`, `0-9` e `_`, ou se repete;
- dois `led` se repetem, ou um passa das 126 posições do quadro;
- uma medida é nula, negativa ou não é um número;
- duas teclas, ou uma tecla e o knob, se sobrepõem;
- algo fica fora da área definida em `[case]`.
