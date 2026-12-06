# Registros de decisão de arquitetura (ADRs)

Um ADR registra **uma decisão estrutural**: o contexto em que foi tomada, as alternativas, o que se
ganha e o que se perde, e o sinal que indica que é hora de revê-la. Decisões menores e pontuais
(correções, ajustes de UI, flags) continuam em
[`docs/hd2d-full-world/DECISIONS.md`](../hd2d-full-world/DECISIONS.md) (D-01 a D-31); quando um ADR
aprofunda uma delas, ele cita o número.

| ADR | Decisão | Relacionadas |
|---|---|---|
| [0001](0001-simulacao-unica-compartilhada.md) | Uma única simulação (`Game`) é a fonte da verdade dos dois frontends | D-01, D-02 |
| [0002](0002-ecs-hibrido-simulacao-em-resource.md) | ECS híbrido: o `Game` vive num `Resource`; o ECS só apresenta | D-01, D-22 |
| [0003](0003-update-serial-encadeado.md) | O `Update` do HD-2D é uma cadeia serial explícita | D-05 |
| [0004](0004-tiles-u8-em-grids-planos.md) | Mapas são grids planos de `u8`; os ids têm nome em `src/tiles.rs` | — |
| [0005](0005-picking-raio-plano-y0.md) | Picking por raio contra o plano `Y = 0` | D-03, D-04 |
| [0006](0006-formato-de-save-faz1.md) | Save em texto `FAZ1`, por linhas, sem dependências | D-06 |
| [0007](0007-estado-global-na-api-wasm.md) | API C do WASM opera sobre um `Game` global em `UnsafeCell` | — |
| [0008](0008-arte-e-audio-gerados-por-codigo.md) | Pixel art e áudio gerados por código, sem assets externos | D-10, D-21 |

Formato de cada ADR: **Status**, **Contexto**, **Problema**, **Alternativas consideradas**,
**Decisão**, **Justificativa**, **Consequências positivas**, **Consequências negativas**,
**Quando reconsiderar**. Para mudar uma decisão, escreva um ADR novo que substitua o antigo e marque
o antigo como "Substituído por NNNN" — não reescreva a história.

O guia de leitura do código, que cita estes ADRs, está em [`docs/learning/`](../learning/00-START-HERE.md).
