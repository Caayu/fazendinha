# Direção de arte — Cozy HD-2D

Ponto de partida: `docs/experiments/cozy-hd2d/art-direction.md` (experimento), estendido para os
11 mapas. Objetivo: o carisma do Fazendinha 2D em profundidade 3D — aconchegante, claro e legível.

## Regras

* **Nada de medieval escuro, sépia, vinheta ou bloom estourado.** Sem pós-processamento de
  bloom/DOF; tonemapping padrão do Bevy; MSAA 4x. Sombras tingidas por luz ambiente azul-clara.
  Único ajuste de imagem: `ColorGrading` pequeno por hora/estação/clima (D-25).
* **Pixel art nítida e em camadas.** Fazendeiro, moradores, animais, culturas e obstáculos vêm de
  `crates/cozy_hd2d/src/pixelart/` (D-21): partes separadas por profundidade, rampa de 6 tons com
  sombras frias e luzes quentes, contorno seletivo (escuro por fora, colorido por dentro), luz-chave
  sempre do alto à esquerda. Ícones e retratos da UI continuam no núcleo (`hd2d_sprites.rs`).
  Amostragem `nearest`, pivô em `Y = 0`, sombra de contato.
* **Animação legível.** Antecipação longa, um quadro de *smear*, impacto segurado, recuperação;
  squash & stretch só sutil; cabelo, chapéu e ferramenta atrasam um pouco (follow-through). O
  efeito no mundo aparece no impacto, não no clique.
* **Cenário com densidade, não com ruído.** Árvores de copa em tufos, rochas compostas, margens
  com taboas e seixos, construções com tábuas, acabamento e pequenos objetos de uso; partículas
  de estação discretas (pétalas, sementes, folhas, neve, respingos).
* **Leitura de jogo primeiro.** Tile arado, regado, cultura madura, obstáculo, porta e alvo do
  clique sempre distinguíveis. A retícula mostra o tile exato (vermelha fora do alcance).
* **Geometria derivada dos tiles.** Cada mapa é montado a partir de `Game::get_tile`, então o que
  bloqueia na simulação parece sólido e o que é andável fica plano.
* **Uma família de materiais.** Cores em vertex color sobre materiais brancos compartilhados
  (sólido, brilhante, janela, lanterna, brasa, copa com vento, grama com vento, céu interno).

## Paleta por área

| Área | Intenção |
|---|---|
| Fazenda | Verdes vivos, casa creme com enxaimel, telhado conforme o estilo escolhido, lago turquesa com píer, pasto cercado |
| Vila Mineral | Praça de pedra clara com fonte, quatro fachadas distintas (Armazém, Rancho, Ferraria, Taverna), rio com ponte de madeira, bandeirolas |
| Casa | Madeira mel, paredes creme, quadro, relógio, prateleira, luminária de cabeceira, janelas com o céu do horário |
| Armazém | Prateleiras coloridas de sementes e potes, balcão claro |
| Rancho | Feno, baldes, ferramentas de criação, tons de madeira avermelhada |
| Ferraria | Piso de pedra, forja com brasas, ferramentas na parede (tons frios + brasa quente) |
| Taverna | Madeira escura aconchegante, garrafas atrás do balcão, lareira de pedra, mesas e barris |
| Celeiro / Galinheiro | Palha dourada, baias, ninhos (ovos dinâmicos) |
| Montanha | Trilha sinuosa, penhascos em degraus (baixos ao sul para não esconder a trilha), boca da caverna com madeiramento, nascente e cascata |
| Mina 1–25 Galerias de Musgo | Pedra cinza-esverdeada, brilho verde-musgo |
| Mina 26–50 Veios de Âmbar | Pedra marrom quente, brilho âmbar |
| Mina 51–75 Abismo Azul | Pedra azul-petróleo, brilho ciano |
| Mina 76–100 Coração da Montanha | Pedra violeta, brilho lilás |

As paletas da mina são as mesmas do renderizador 2D, levemente clareadas para a luz 3D.

## Iluminação

* Exterior: ciclo contínuo a partir de `game.minutes` (amanhecer rosado, meio-dia branco-quente,
  entardecer pêssego, noite azul legível com janelas, postes e vaga-lumes âmbar). Chuva reduz o
  sol e esfria o ambiente.
* Interior: luz quente constante, sombras do sol desligadas, janelas mostram o céu do horário.
* Mina: luz principal quente e ambiente neutro forte o bastante para ler rochas e minérios
  (BUG-22); a cor de cada bioma vem das luzes da paleta, das tochas e da lanterna do jogador.

## Assets e licenças

| Asset | Origem | Licença |
|---|---|---|
| Fira Sans Regular/Bold (`assets/fonts/`) | Mozilla / Carrois (distribuída com o Bevy) | SIL Open Font License 1.1 (`FiraSans-License.txt`) |
| Shaders `terrain.wesl`, `water.wesl`, `wind_foliage.wesl` | Escritos para este projeto | Licença do projeto |
| Personagens, animais, culturas, obstáculos | Gerados por código (`crates/cozy_hd2d/src/pixelart/`) | Licença do projeto |
| Ícones, retratos | Gerados por código no núcleo (`hd2d_sprites.rs`, `render.rs`) | Licença do projeto |
| Ícones de glifo da UI | Gerados por código (`ui/mod.rs::draw_glyph`) | Licença do projeto |
| Geometria 3D | Procedural (`scene/kit.rs` e construtores de mapa) | Licença do projeto |
| Áudio | Tons sintetizados em tempo de execução (`audio.rs`) | Licença do projeto |

Nenhum asset de terceiros além da fonte foi adicionado.
