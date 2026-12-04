# Direção Artística — Fazendinha Vale Verde (Cozy HD-2D)

## 1. Identidade Visual Própria

A direção artística do experimento busca responder diretamente à pergunta central do projeto: **como transportar o carisma rural 2D do Fazendinha Vale Verde para o espaço tridimensional sem cair na estética escura, sépia ou excessivamente dramática comum em RPGs medievais HD-2D?**

A síntese visual adotada combina cinco pilares:

1. **Profundidade material e leitura tátil (*Octopath Traveler II*):** telhados com fiadas sobrepostas em relevo 3D, paredes de reboco creme emolduradas por enxaimel de nogueira, fundações de pedra com cunhais aparentes e sulcos tridimensionais nos canteiros arados.
2. **Luz solar abundante e preenchimento celeste (*Animal Crossing: New Horizons*):** sombras sempre tingidas por luz ambiente azulada clara vinda do céu (`GlobalAmbientLight` fria e generosa), preservando a vivacidade natural dos verdes sem áreas pretas ou pesadas.
3. **Carisma e nitidez da pixel art (*Eastward*):** sprites renderizados com `ImageSampler::nearest()`, sem borrões bilineares, com proporção 1:1 preservada frente à câmera ortográfica de `40°`.
4. **Atmosfera bucólica acolhedora (*Harvest Moon: Back to Nature* / *Story of Seasons*):** casa da fazenda com varanda de madeira, floreiras floridas sob janelas com venezianas verde-sálvia, chaminé de tijolos soltando fumaça branca suave, poço de pedra coberto, lago cristalino com píer de pesca e pasto cercado com celeiro vermelho e galinheiro.
5. **Clareza funcional de cultivo (*Stardew Valley*):** leitura imediata do estado de cada tile — grama aberta, canteiro arado seco, canteiro regado escuro e brilhante, quatro estágios distintos de crescimento das lavouras e retículo 3D preciso no solo.

---

## 2. Ciclo Solar e Atmosfera Cromática

Todas as transições de horário são interpoladas continuamente a partir de `game.minutes` (e inspecionáveis instantaneamente com `F5`–`F8`), evitando estritamente filtros sépia, vinhetas, neblina permanente, desfoque exagerado ou *bloom* estourado:

| Período | Horário de Referência | Paleta e Intenção Artística |
| :--- | :--- | :--- |
| **Amanhecer (`F5`)** | `06:15` | Luz solar delicadamente rosada em ângulo baixo a leste, sombras longas suaves e preenchimento ambiente lavanda-azulado fresco. |
| **Meio-Dia (`F6`)** | `12:30` | Iluminação solar branca-quente luminosa e limpa, verdes vibrantes e naturais, nuvens suaves deslizando sobre o gramado (*cloud dapple*) e cintilação cristalina no lago. |
| **Entardecer (`F7`)** | `17:45` | Tons suaves de pêssego e damasco (nunca marrom/sépia), sombras alongadas para leste e início gradual do brilho interno nas janelas. |
| **Noite (`F8`)** | `21:00` | Noite azulada, tranquila e perfeitamente legível, aquecida pelo brilho âmbar convidativo nas janelas da casa, na mansarda, nos postes da estrada e pelos vaga-lumes dourados próximos ao lago. |

---

## 3. Integração Harmônica entre Pixel Art 2D e Mundo 3D

- **Ancoragem física sem flutuação:** todos os sprites (fazendeiro, vaca, ovelhas, galinhas, culturas e elementos do campo) têm pivô exato em `Y = 0.0`, acompanhados por sombra de contato elíptica suave sob os pés e sombra direcional projetada em tempo real pela luz do sol.
- **Reação ambiental viva:** copas volumétricas das árvores (incluindo árvores floridas rosadas de primavera), grama campestre, flores silvestres e todas as lavouras plantadas balançam suavemente em ondas viajantes de vento (`wind_foliage.wesl`), enquanto a chaminé solta lufadas ascendentes de fumaça e pétalas/vaga-lumes flutuam pelo vale.
