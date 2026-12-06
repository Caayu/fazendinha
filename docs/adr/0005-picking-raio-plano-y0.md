# ADR 0005 · Picking por raio contra o plano `Y = 0`

**Status:** aceito (aprofunda D-03 e D-04).

## Contexto

No HD-2D o jogador clica numa cena 3D vista por uma câmera inclinada, mas a simulação pensa em
tiles 2D. Precisamos de uma função "cursor na tela → tile da simulação" que concorde exatamente com
o que a simulação vai fazer (`Game::click_target`, `Game::click_world`).

## Problema

Picking por malha/física acerta o objeto visível (o topo de uma árvore, um telhado), que pode estar
sobre outro tile — e divergir da colisão e do alcance da simulação.

## Alternativas consideradas

1. **Raycast contra a geometria** (malhas ou colisores de física): preciso no visual, caro, exige
   colisores e diverge da regra 2D.
2. **Buffer de ids na GPU** (renderizar ids de tile numa textura e ler o pixel): exato, mas exige
   um passe extra e leitura GPU→CPU assíncrona.
3. **Interseção analítica do raio do cursor com o plano do chão `Y = 0`** (escolhida).

## Decisão

Todo tile andável fica em `Y = 0` (o relevo só existe sob a água e fora da área jogável — teste
`walkable_tiles_stay_flat_on_every_outdoor_map` em `crates/cozy_hd2d/src/scene/ground.rs`). O
sistema `update_hover` (`crates/cozy_hd2d/src/sim.rs`) lança o raio da câmera pelo cursor e o
intersecta com o chão usando a API do Bevy:

```rust
if let Ok(ray) = camera.viewport_to_world(cam_tf, pos) {
    if let Some(d) = ray.intersect_plane(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y)) {
        let hit = ray.get_point(d);
        hover.cursor_sim = Some(world_to_sim(hit));
    }
}
```

A matemática por trás de `intersect_plane` para o plano horizontal que passa pela origem:

```text
raio:  P(t) = O + t·D          (O = origem na câmera, D = direção pelo pixel do cursor)
plano: y = 0                   (normal N = +Y, ponto Q = (0, 0, 0))
t = ((Q − O)·N) / (D·N) = −O.y / D.y   (sem interseção se D.y ≈ 0 ou se t < 0)
ponto = O + t·D
```

`world_to_sim` multiplica por 16 (pixels da simulação por tile) e `world_to_tile` em
`crates/cozy_hd2d/src/coords.rs` arredonda como a simulação (`floor` e `>> 4`).

O tile resultante passa por `Game::click_target`; a retícula mostra exatamente esse tile (vermelha
quando fora de alcance).

## Justificativa

Custo O(1) por quadro, zero assets de colisão, e o mesmo modelo mental da simulação: o chão é um
plano de tiles.

## Consequências positivas

* O que a retícula mostra é o que o clique faz (D-04).
* Personagens têm prioridade pelas mesmas regras da simulação (`Game::npc_at_click`,
  `Game::animal_at_click`, ADR 0001).

## Consequências negativas

* Clicar no topo de um objeto alto seleciona o tile do chão atrás dele, não o objeto; o jogador
  aprende a mirar no pé.
* Introduzir relevo andável (morros, escadas reais) quebraria a premissa.

## Quando reconsiderar

* Se o mundo ganhar níveis de altura andáveis (Farm Builder com plataformas, Discovery com
  terreno elevado): aí será preciso intersectar com o "chão" de cada nível ou usar ids na GPU.
