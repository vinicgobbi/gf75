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
| `led` | não | ausente | Posição do LED no teclado |

O `id` é o que liga a tecla à prévia e, nas próximas etapas, às cores por tecla e
aos efeitos. Ele não deve mudar depois de publicado.

O `led` fica ausente enquanto o mapa de LEDs não for validado no teclado real
([#21](https://github.com/vinicgobbi/gf75/issues/21)).

### Knob

`x` e `y` indicam o centro do knob, e `diameter`, o diâmetro.

## Validação

O layout é recusado quando:

- o `format` não é suportado;
- há um campo desconhecido;
- um `id` é vazio, tem caracteres fora de `a-z`, `0-9` e `_`, ou se repete;
- dois `led` se repetem;
- uma medida é nula, negativa ou não é um número;
- duas teclas, ou uma tecla e o knob, se sobrepõem;
- algo fica fora da área definida em `[case]`.
