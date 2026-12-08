# Omega — guia de uso do logo

## A ideia
O **Ω de pixel**: o Ω montado em blocos numa grade de 8 × 8, o mesmo idioma da pixel art das animações do Omega (o
Omeguinha da pílula do Modo Omega e o mascote do Claude no dock). O nome **OMEGA** usa letras de pixel 5 × 7 desenhadas
para o logo, na mesma grade. Não há fonte a licenciar: tudo é geometria.

## Arquivos (`final/`)
| Uso | Arquivo |
|---|---|
| Símbolo, mestre (256, bloco de 28) | `omega-symbol.svg` |
| Símbolo para 16–48 px (grade 8 × 8 exata) | `omega-symbol-small.svg` |
| Horizontal / empilhado | `omega-horizontal.svg`, `omega-stacked.svg` |
| Horizontal sobre fundo escuro | `omega-horizontal-on-dark.svg` |
| Ícone de app (Ω branco no azul) | `omega-app-tile.svg` |
| Uma cor, invertido, quadrado | `symbol/omega-symbol-{black,white,mono-3884fc,mono-141413,square}.svg`, `lockups/*` |
| Ícones web e favicon | `symbol/favicon.ico` (16/32/48), `favicon-*.png`, `icon-192/512.png`, `apple-touch-icon.png`, `site.webmanifest`, `head-snippet.html` |
| Apresentação | `presentation.html`, `slides/*.png` |
| Regenerar tudo | `kit.py` (mestres) e `../build.py` (conceitos) |

## Cores
| | HEX | RGB | CMYK (aprox.) | Pantone (aprox.) |
|---|---|---|---|---|
| Azul Omega | `#3884FC` | 56 132 252 | 78 48 0 1 | 2727 C |
| Tinta | `#141413` | 20 20 19 | 0 0 5 92 | Black 6 C |
| Marfim | `#FAF9F5` | 250 249 245 | 0 0 2 2 | — |

- O Ω é azul; o nome é tinta (no claro) ou branco (no escuro).
- Em uma cor: tudo azul, tudo tinta ou tudo branco.
- Contraste: o azul sobre o marfim dá cerca de 3,5:1. Serve para o logo e outros elementos gráficos, mas não para texto pequeno.

## Área de proteção e tamanhos mínimos
- **Área livre**: 2 blocos da grade (¼ da altura do Ω) em todos os lados. Nada entra nesse espaço.
- **Símbolo**: mínimo de 16 px. De 16 a 48 px use `omega-symbol-small.svg`, em tamanhos múltiplos de 8 (16, 24, 32, 40,
  48). Assim cada bloco cai em pixels inteiros.
- **Horizontal**: mínimo de 24 px de altura. Abaixo disso, use só o símbolo.
- Em telas, prefira tamanhos em que um bloco tenha uma quantidade inteira de pixels. Ao ampliar, use sempre
  "vizinho mais próximo" (`image-rendering: pixelated`), nunca suavização.

## Fundos
- **Aprovados**: marfim, branco e tinta (Ω azul + nome branco); azul `#3884FC` só com o Ω branco (ícone de app).
- **Fotos**: use a versão branca sobre áreas escuras e calmas.

## Não fazer
- Arredondar, inclinar, contornar ou sombrear os blocos; aplicar degradê.
- Desenhar o Ω com uma fonte ou trocar o nome por outra fonte no logo. (Texto corrido pode usar serifa; o logo, não.)
- Esticar, comprimir ou girar.
- Mudar a distância ou a proporção entre o Ω e o nome.
- Redimensionar com suavização (o Ω fica borrado).
- Usar o azul do Ω sobre o próprio azul ou sobre fundos coloridos e agitados.

## Observações
- Não foi feita busca de marca registrada. O Ω também é símbolo de outras marcas (relógios, por exemplo); faça uma busca
  profissional antes de qualquer uso público ou comercial.
- Os valores de CMYK e Pantone são aproximações a partir do HEX; confira numa prova de cor antes de imprimir.
