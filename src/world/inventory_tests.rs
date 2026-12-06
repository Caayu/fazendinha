//! Testes de regressão do AUD-03 (itens perdidos com a mochila cheia), do AUD-07 (cocho que
//! nunca esvaziava) e do AUD-10 (regar o que já estava regado gastava água).
//!
//! Todos seguem o mesmo roteiro: monta um `Game::new()`, enche a mochila com itens que **não**
//! são o que a ação vai render (`fill_inventory_except`), executa a ação pelo mesmo caminho que o
//! jogo usa e confere que **nada** mudou no mundo — o obstáculo, a cultura, o produto do animal e
//! a energia continuam onde estavam — ou, no caso do cocho, que o estoque desce uma porção por
//! animal por dia.

use super::*;
use crate::tiles::obstacle;

/// Enche os 24 espaços com itens diferentes entre si e diferentes de `keep_out`, para que nada
/// empilhe e nenhum espaço fique livre. Sementes (12 ids) e colheitas (12 ids) bastam.
fn fill_inventory_except(game: &mut Game, keep_out: &[u16]) {
    let ids = (ITEM_SEED_BASE..ITEM_SEED_BASE + 12)
        .chain(ITEM_CROP_BASE..ITEM_CROP_BASE + 12)
        .chain(ITEM_FISH_BASE..ITEM_FISH_BASE + FISH_COUNT as u16)
        .filter(|id| !keep_out.contains(id));
    for (slot, item) in game.inv.iter_mut().zip(ids) {
        *slot = InvSlot { item, count: 1 };
    }
    assert!(game.inv.iter().all(|s| s.item != ITEM_NONE));
}

/// `add_item` é tudo ou nada, e uma pilha cheia transborda para um espaço novo em vez de perder
/// o excedente (antes a soma saturava em 65 535 e o resto sumia).
#[test]
fn add_item_is_all_or_nothing_and_overflows_into_a_new_slot() {
    let mut g = Game::new();
    fill_inventory_except(&mut g, &[ITEM_WOOD]);
    let before = g.inv;
    assert!(!g.add_item(ITEM_WOOD, 1));
    assert!(!g.add_items(&[(ITEM_SEED_BASE, 1), (ITEM_WOOD, 1)]));
    // `InvSlot` não implementa `PartialEq`; compara os pares (id, quantidade).
    let pairs = |inv: &[InvSlot; INV_SIZE]| inv.map(|s| (s.item, s.count));
    assert_eq!(pairs(&g.inv), pairs(&before), "uma falha não muda nada");

    let mut g = Game::new();
    g.inv = [InvSlot::default(); INV_SIZE];
    g.inv[0] = InvSlot {
        item: ITEM_STONE,
        count: u16::MAX - 1,
    };
    assert!(g.add_item(ITEM_STONE, 5));
    assert_eq!(
        (g.inv[0].count, g.inv[1].item, g.inv[1].count),
        (u16::MAX, ITEM_STONE, 4)
    );
}

/// Machado, picareta e foice não tiram o obstáculo se o que ele rende não cabe; colher, recolher
/// ovo/flor e ordenhar também não mudam nada. Sem tile mudado, a energia não é cobrada.
#[test]
fn a_full_backpack_never_destroys_what_it_cannot_receive() {
    let mut g = Game::new();
    g.map = MapId::Farm;
    let idx = |x: usize, y: usize| y * FARM_W + x;
    let cases = [
        (ITEM_AXE, obstacle::BRANCH),
        (ITEM_PICKAXE, obstacle::STONE),
        (ITEM_PICKAXE, obstacle::ORE_ROCK),
        (ITEM_SCYTHE, obstacle::TALL_GRASS),
    ];
    fill_inventory_except(
        &mut g,
        &[
            ITEM_WOOD,
            ITEM_STONE,
            ITEM_ORE,
            ITEM_FODDER,
            ITEM_CROP_BASE + 5,
        ],
    );
    for (tool, obs) in cases {
        g.farm_plots[idx(6, 20)].obstacle = obs;
        assert!(!g.apply_tool_on_tile(tool, 1, 6, 20), "{tool} em {obs}");
        assert_eq!(g.farm_plots[idx(6, 20)].obstacle, obs);
    }
    // Ovo e flor no chão, cultura madura.
    for obs in [obstacle::EGG, obstacle::WILDFLOWER] {
        g.farm_plots[idx(7, 20)].obstacle = obs;
        g.try_harvest_or_pickup(7, 20);
        assert_eq!(g.farm_plots[idx(7, 20)].obstacle, obs);
    }
    g.farm_plots[idx(8, 20)] = FarmPlot {
        tilled: true,
        has_crop: true,
        crop: 5,
        days_grown: 9,
        harvest_ready: true,
        ..FarmPlot::default()
    };
    g.try_harvest_or_pickup(8, 20);
    assert!(g.farm_plots[idx(8, 20)].harvest_ready);
    // Vaca com leite pronto, ordenhadeira na mão: o leite continua pronto.
    let cow = g
        .animals
        .iter()
        .position(|a| a.kind == AnimalKind::Cow)
        .unwrap();
    g.animals[cow].product_ready = true;
    g.inv[0] = InvSlot {
        item: ITEM_MILKER,
        count: 1,
    };
    g.selected_slot = 0;
    assert!(g.care_for_animal(cow));
    assert!(g.animals[cow].product_ready);
}

/// Pescar exige espaço para o peixe antes de cobrar energia: com a mochila cheia, o arremesso
/// é recusado e a energia fica igual.
#[test]
fn fishing_refuses_to_cast_without_room_for_the_catch() {
    let mut g = Game::new();
    g.map = MapId::Farm;
    fill_inventory_except(&mut g, &[]);
    let energy = g.energy;
    g.try_cast_fishing_rod(-1, -1);
    assert_eq!(g.energy, energy);
    assert_eq!(g.fishing.mode, FishingMode::Idle);
}

/// AUD-07: uma porção alimenta um animal por um dia. Com 3 animais e 6 porções (o começo de um
/// jogo novo), o cocho esvazia em duas manhãs e, na terceira noite, ninguém comeu. Abastecer
/// alimenta na hora quem está com fome, descontando do estoque.
#[test]
fn the_trough_spends_one_portion_per_animal_per_day() {
    let mut g = Game::new();
    let animals = g.animals.len() as u16;
    assert_eq!((animals, g.trough_feed), (3, 6));
    g.advance_day(false);
    assert_eq!(
        g.trough_feed,
        6 - animals,
        "a manhã serviu uma porção a cada um"
    );
    assert!(g.animals.iter().all(|a| a.fed_today));
    g.advance_day(false);
    assert_eq!(g.trough_feed, 0);
    g.advance_day(false);
    assert!(
        g.animals.iter().all(|a| !a.fed_today),
        "sem ração, ninguém comeu"
    );

    // Abastecer com 1 feno (3 porções) alimenta os 3 animais com fome e esvazia o cocho.
    g.inv[0] = InvSlot {
        item: ITEM_FODDER,
        count: 1,
    };
    g.selected_slot = 0;
    g.fill_trough();
    assert_eq!(g.trough_feed, 0);
    assert!(g.animals.iter().all(|a| a.fed_today));
}

/// AUD-10: regar um canteiro já regado não gasta carga (a energia já seguia essa regra).
#[test]
fn watering_a_wet_plot_spends_no_water() {
    let mut g = Game::new();
    g.map = MapId::Farm;
    let idx = 20 * FARM_W + 6;
    g.farm_plots[idx].tilled = true;
    let charges = g.water_charges;
    assert!(g.apply_tool_on_tile(ITEM_WATERING_CAN, 1, 6, 20));
    assert_eq!(g.water_charges, charges - 1);
    assert!(!g.apply_tool_on_tile(ITEM_WATERING_CAN, 1, 6, 20));
    assert_eq!(g.water_charges, charges - 1);
}
