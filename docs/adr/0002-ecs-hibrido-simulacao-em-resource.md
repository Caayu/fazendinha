# ADR 0002 · ECS híbrido: o `Game` vive num `Resource`, o ECS só apresenta

**Status:** aceito.

## Contexto

O Bevy é uma engine ECS: entidades são ids, componentes são dados e sistemas são funções que
consultam componentes e recursos. O app HD-2D (`crates/cozy_hd2d`) precisa usar a simulação
compartilhada (ADR 0001), que é um struct Rust comum (`fazendinha_wasm::world::Game`).

Em `crates/cozy_hd2d/src/sim.rs` o `Game` fica dentro de um recurso:

```rust
pub struct SimResource {
    pub game: Game,
    /// Bumped whenever `game` is replaced (new game, load): the scene is rebuilt from scratch.
    pub epoch: u32,
    ...
}
```

## Problema

Como encaixar uma simulação orientada a objetos (um struct com vetores de animais, aldeões,
canteiros) numa engine orientada a dados, sem duplicar regras e sem perder os benefícios do ECS
para a apresentação?

## Alternativas consideradas

1. **Simulação inteira como ECS**: cada animal, canteiro e aldeão vira entidade; regras viram
   sistemas. Descartada: duplicaria as regras do jogo 2D (ADR 0001) e exigiria reescrever e
   revalidar todo o comportamento.
2. **Espelhar o `Game` em componentes a cada quadro** (copiar tudo para entidades e deixar
   sistemas lerem os componentes). Descartada: duas cópias do estado e custo de cópia por quadro.
3. **`Game` num `Resource`; ECS para cena, atores, UI, áudio e iluminação** (escolhida).

## Decisão

* Um único `ResMut<SimResource>` é avançado por `step_simulation` e modificado pelos sistemas de
  entrada/ações.
* Entidades do ECS representam **apresentação**: malhas da cena, sprites de atores, nós de UI,
  luzes, partículas. Sistemas `sync_*` (em `actors.rs`) leem o `Game` e criam/atualizam/removem
  entidades.
* Para não refazer trabalho a cada quadro, os `sync_*` comparam uma **assinatura** (hash do dado de
  origem) e só tocam nas entidades quando ela muda; cenas inteiras ficam em cache por `SceneKey`.

## Justificativa

A regra continua única; o ECS é usado onde ele é forte: muitas entidades visuais homogêneas,
consultas por componente, materiais compartilhados, schedules e UI.

## Consequências positivas

* O HD-2D pode ser reescrito visualmente sem tocar em regras.
* O `Game` continua testável sem Bevy.
* A fronteira é clara: quem escreve no `Game` são poucos sistemas (entrada, ações da UI, passo da
  simulação, persistência).

## Consequências negativas

* Quase todo sistema acessa o mesmo recurso; o paralelismo automático do Bevy entre sistemas que
  tocam `SimResource` é limitado (ver ADR 0003). O efeito disso em tempo de quadro **não foi
  medido** isoladamente.
* Mudanças no `Game` precisam ser detectadas por comparação (assinaturas), não por
  `Changed<T>`, porque o `Game` não é um componente por entidade.
* Quem vem do Bevy "puro" estranha não ver componentes de gameplay.

## Quando reconsiderar

* Se uma área nova tiver milhares de agentes simulados (por exemplo um ecossistema vivo) e o
  custo do `Vec` + varredura no `Game` aparecer em medições, essa área pode ganhar uma
  representação orientada a dados (SoA) dentro do próprio `Game` — ainda sem duplicar regras no
  ECS.
* Se o jogo 2D deixar de existir, migrar partes da simulação para o ECS deixa de causar
  duplicação; ainda assim, só com testes de equivalência.
