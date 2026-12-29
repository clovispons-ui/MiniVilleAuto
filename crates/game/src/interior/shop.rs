//! Achats (P40) : catalogue des magasins, règles d'achat pures et testées, puis le menu d'achat
//! (↑ ↓ pour choisir, Entrée pour acheter, E ou Retour pour fermer).
//!
//! Chaque commerce vend selon son enseigne : vivres, soins, tenues. Trois lieux placés à la main
//! (voir `venues`) vendent des voitures, repeignent la voiture conduite, ou (armurerie) exposent
//! des armes à feu (P42).

use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::layout::{COUNTER, COUNTER_RANGE};
use super::panic::Unrest;
use super::venues::VENUES;
use super::{Doors, Flash, Inside, Prompt, Transition};
use crate::combat::rules::{MAX_AMMO, WEAPONS};
use crate::core::{
    DrivenBy, Model, Money, Parked, Player, PlayerMode, Police, Traffic, VEHICLE_MAX_HP, Vehicle,
    VehicleHealth, WantedLevel,
};
use crate::input::{Action, LastDevice};
use crate::player::Occupied;
use crate::session::SaveNow;
use crate::session::estate::{Estate, Gear, MAX_ITEMS};
use crate::session::logic::format_money;
use crate::vehicle::catalog::{BRANDS, SHADES, SPECS, Spec, palette};
use crate::vehicle::civilian::Repaint;

/// Une tenue : nom et prix. Les vêtements eux-mêmes sont dans `rig::look::Look::player`.
pub struct Outfit {
    pub name: &'static str,
    pub price: u32,
}

pub const OUTFITS: [Outfit; 5] = [
    Outfit {
        name: "Tenue d'origine",
        price: 0,
    },
    Outfit {
        name: "Bleu marine",
        price: 100,
    },
    Outfit {
        name: "Veste rouge",
        price: 120,
    },
    Outfit {
        name: "Tout noir",
        price: 150,
    },
    Outfit {
        name: "Costume doré",
        price: 400,
    },
];

/// Cagoule : les témoins ne peuvent plus décrire le visage (voir `police::report`).
pub const MASK_PRICE: u32 = 90;
/// Crochets pour les serrures de voiture : lot, et plus qu'on en porte.
pub const PICKS_PRICE: u32 = 60;
pub const PICKS_PACK: u32 = 3;
pub const PICKS_MAX: u32 = 12;
pub const SNACK_PRICE: u32 = 8;
pub const MEAL_PRICE: u32 = 20;
pub const MEDKIT_PRICE: u32 = 60;
pub const MEDKIT_PACK_PRICE: u32 = 150;
pub const REPAINT_PRICE: u32 = 200;
/// Prix d'une voiture à la concession : multiple du prix de recel.
pub const CAR_PRICE_FACTOR: u32 = 4;
/// Les vendeurs ne servent qu'à moins de cette distance du comptoir ou de la porte (m).
const MENU_RANGE: f32 = 4.5;
/// Distance de la porte de la carrosserie à laquelle on peut se garer pour repeindre (m).
const BODYSHOP_RANGE: f32 = 7.0;
/// À pied au comptoir : la voiture laissée à moins de cette distance de la porte (m) est celle
/// qu'on repeint. Plus loin que `BODYSHOP_RANGE`, où E ouvre le menu au lieu de faire descendre.
const LEFT_OUTSIDE_RANGE: f32 = 25.0;
/// Vitesse maximale dans la carrosserie (m/s).
const BODYSHOP_SPEED: f32 = 4.0;
/// Nombre de lignes affichées en même temps dans le menu.
const MAX_ROWS: usize = 12;

/// Ce qu'un type de commerce vend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stock {
    /// Vivres (boulangerie, café, épicerie…), un peu de soins.
    General,
    /// Pharmacie.
    Care,
    /// Tenues (boutique, chaussures, coiffure…).
    Clothes,
    /// Concession : voitures du catalogue.
    Dealer,
    /// Armurerie : armes à feu et munitions.
    Arms,
    /// Carrosserie : peinture de la voiture conduite.
    Paint,
}

/// Le stock d'un commerce d'après le nom de son enseigne.
pub fn stock_for(label: &str) -> Stock {
    match label {
        "PHARMACIE" => Stock::Care,
        "BOUTIQUE" | "CHAUSSURES" | "COIFFURE" | "BEAUTE" | "OPTICIEN" | "BIJOUTERIE" => {
            Stock::Clothes
        }
        _ => Stock::General,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Snacks(u32),
    Medkits(u32),
    Outfit(usize),
    /// Cagoule, mise et retirée avec sa touche.
    Mask,
    /// Des crochets de serrurier.
    Picks(u32),
    Car(usize),
    Paint(usize),
    /// Une arme (indice dans `WEAPONS`) avec ses premières munitions.
    Weapon(usize),
    /// Une boîte de munitions pour cette arme.
    Ammo(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub name: String,
    pub price: u32,
    pub effect: Effect,
}

fn offer(name: &str, price: u32, effect: Effect) -> Offer {
    Offer {
        name: name.to_owned(),
        price,
        effect,
    }
}

/// Prix d'une voiture à la concession : quatre fois le prix de recel, arrondi à 100 €.
pub fn car_price(spec: &Spec) -> u32 {
    (spec.value * CAR_PRICE_FACTOR).div_ceil(100) * 100
}

/// Nom d'une peinture de la palette : couleur de marque, puis neutres.
pub fn paint_name(i: usize) -> String {
    match BRANDS.get(i) {
        Some(b) => format!("Teinte {}", b.name),
        None => SHADES
            .get(i - BRANDS.len())
            .map_or_else(|| "Peinture".to_owned(), |s| s.name.to_owned()),
    }
}

/// Les lignes du menu d'un stock.
pub fn offers(stock: Stock) -> Vec<Offer> {
    match stock {
        Stock::General => vec![
            offer("Casse-croûte", SNACK_PRICE, Effect::Snacks(1)),
            offer("Repas complet (3 vivres)", MEAL_PRICE, Effect::Snacks(3)),
            offer("Trousse de soins", MEDKIT_PRICE + 10, Effect::Medkits(1)),
        ],
        Stock::Care => vec![
            offer("Trousse de soins", MEDKIT_PRICE, Effect::Medkits(1)),
            offer("Lot de 3 trousses", MEDKIT_PACK_PRICE, Effect::Medkits(3)),
        ],
        Stock::Clothes => OUTFITS
            .iter()
            .enumerate()
            .map(|(i, o)| offer(o.name, o.price, Effect::Outfit(i)))
            .chain([offer("Cagoule", MASK_PRICE, Effect::Mask)])
            .collect(),
        Stock::Dealer => SPECS
            .iter()
            .enumerate()
            .map(|(i, s)| offer(&s.full_name(), car_price(s), Effect::Car(i)))
            .collect(),
        Stock::Arms => WEAPONS
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let name = if w.uses_ammo {
                    format!("{} ({} munitions)", w.name, w.start_ammo)
                } else {
                    w.name.to_owned()
                };
                offer(&name, w.price, Effect::Weapon(i))
            })
            .chain(
                WEAPONS
                    .iter()
                    .enumerate()
                    .filter(|(_, w)| w.uses_ammo)
                    .map(|(i, w)| {
                        offer(
                            &format!("{} : {} munitions", w.name, w.box_size),
                            w.box_price,
                            Effect::Ammo(i),
                        )
                    }),
            )
            .chain([offer(
                &format!("Crochets de serrurier ({PICKS_PACK})"),
                PICKS_PRICE,
                Effect::Picks(PICKS_PACK),
            )])
            .collect(),
        Stock::Paint => (0..palette().len())
            .map(|i| offer(&paint_name(i), REPAINT_PRICE, Effect::Paint(i)))
            .collect(),
    }
}

/// Résultat d'un achat réussi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Rien d'autre à faire : message à afficher.
    Done(String),
    /// La carrosserie doit repeindre la voiture (indice de peinture) ; l'argent est déjà prélevé
    /// par l'appelant une fois la voiture trouvée.
    Repaint(usize),
}

/// Applique un achat : vérifie l'argent et les conditions, prélève, remplit `gear` ou `estate`.
/// `Err` porte le message du vendeur ; rien n'a alors changé.
pub fn purchase(
    offer: &Offer,
    money: &mut u32,
    gear: &mut Gear,
    estate: &mut Estate,
) -> Result<Outcome, String> {
    let missing = |price: u32| format!("Il te manque {} €", format_money(price - *money));
    match offer.effect {
        Effect::Paint(i) => {
            if *money < offer.price {
                return Err(missing(offer.price));
            }
            Ok(Outcome::Repaint(i))
        }
        Effect::Outfit(i) if gear.owns_outfit(i) => {
            // Déjà achetée : on la remet gratuitement.
            gear.outfit = i;
            Ok(Outcome::Done(format!("Tu portes : {}", OUTFITS[i].name)))
        }
        Effect::Mask if gear.mask => Err("Tu as déjà une cagoule".to_owned()),
        _ if *money < offer.price => Err(missing(offer.price)),
        Effect::Picks(_) if gear.picks >= PICKS_MAX => Err(format!("{PICKS_MAX} crochets au plus")),
        Effect::Picks(n) => {
            gear.picks = (gear.picks + n).min(PICKS_MAX);
            *money -= offer.price;
            Ok(Outcome::Done(format!("{} crochets en poche", gear.picks)))
        }
        Effect::Mask => {
            gear.mask = true;
            *money -= offer.price;
            Ok(Outcome::Done("Cagoule achetée : mets-la avec B".to_owned()))
        }
        Effect::Snacks(n) | Effect::Medkits(n) => {
            let (stock, label) = match offer.effect {
                Effect::Snacks(_) => (&mut gear.snacks, "vivres"),
                _ => (&mut gear.medkits, "trousses"),
            };
            if *stock + n > MAX_ITEMS {
                return Err(format!("Tu ne peux pas porter plus de {MAX_ITEMS} {label}"));
            }
            *stock += n;
            *money -= offer.price;
            Ok(Outcome::Done(format!("Acheté : {}", offer.name)))
        }
        Effect::Weapon(i) if gear.owns_weapon(i) => {
            Err(format!("Tu as déjà : {}", WEAPONS[i].name))
        }
        Effect::Weapon(i) => {
            gear.arms |= 1 << i;
            let weapon = WEAPONS[i];
            gear.loaded[i] = weapon.start_ammo.min(weapon.magazine_size);
            gear.ammo[i] = (gear.ammo[i] + weapon.start_ammo).min(MAX_AMMO);
            *money -= offer.price;
            Ok(Outcome::Done(format!("Acheté : {}", WEAPONS[i].name)))
        }
        Effect::Ammo(i) if !WEAPONS[i].uses_ammo => {
            Err("Cette arme n'utilise pas de munitions".to_owned())
        }
        Effect::Ammo(i) if !gear.owns_weapon(i) => {
            Err(format!("Achète d'abord : {}", WEAPONS[i].name))
        }
        Effect::Ammo(i) if gear.ammo[i] >= MAX_AMMO => {
            Err("Tu ne peux pas porter plus de munitions".to_owned())
        }
        Effect::Ammo(i) => {
            gear.ammo[i] = (gear.ammo[i] + WEAPONS[i].box_size).min(MAX_AMMO);
            *money -= offer.price;
            Ok(Outcome::Done(format!("Munitions : {}", WEAPONS[i].name)))
        }
        Effect::Outfit(i) => {
            gear.wardrobe |= 1 << i;
            gear.outfit = i;
            *money -= offer.price;
            Ok(Outcome::Done(format!("Tu portes : {}", OUTFITS[i].name)))
        }
        Effect::Car(spec) => {
            let Some(prop) = estate.owned.iter().find(|id| estate.has_room(id)).cloned() else {
                return Err("Aucune place : achète une planque avec un garage libre".to_owned());
            };
            estate.store(&prop, spec, SPECS[spec].brand, VEHICLE_MAX_HP);
            *money -= offer.price;
            let place = crate::interior::props::index_of(&prop)
                .map_or("ton garage", |p| crate::interior::props::PROPERTIES[p].name);
            Ok(Outcome::Done(format!(
                "{} livrée : {place}",
                SPECS[spec].full_name()
            )))
        }
    }
}

/// Le menu ouvert : quel stock, quelle ligne est choisie.
#[derive(Debug, Clone, Copy)]
pub struct Menu {
    pub stock: Stock,
    pub selected: usize,
}

#[derive(Resource, Default)]
pub struct ShopMenu {
    pub open: Option<Menu>,
    /// Fermé pendant cette image : `interact` ne le rouvre pas avec la même pression de E.
    pub just_closed: bool,
    /// Repeinture payée, à appliquer à la voiture conduite : (peinture, prix).
    pub pending_paint: Option<(usize, u32)>,
}

#[derive(Component)]
pub(super) struct MenuPanel;
#[derive(Component)]
pub(super) struct MenuText;

pub(super) fn spawn_menu_ui(commands: &mut Commands) {
    commands
        .spawn((
            Name::new("Menu d'achat"),
            MenuPanel,
            DespawnOnExit(crate::core::AppState::Playing),
            GlobalZIndex(28),
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: percent(18),
                margin: UiRect::left(px(-260)),
                width: px(520),
                padding: UiRect::all(px(16)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.04, 0.05, 0.08, 0.88)),
            Visibility::Hidden,
        ))
        .with_child((
            MenuText,
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(22.0),
                ..default()
            },
            TextColor(Color::WHITE),
        ));
}

/// Texte du menu : titre, lignes (la choisie marquée), aide.
pub fn menu_text(
    title: &str,
    stock: Stock,
    selected: usize,
    money: u32,
    gear: &Gear,
    device: LastDevice,
) -> String {
    let rows = offers(stock);
    let first = selected.saturating_sub(MAX_ROWS - 1);
    let mut out = format!("{title}   ·   {} €\n\n", format_money(money));
    for (i, o) in rows.iter().enumerate().skip(first).take(MAX_ROWS) {
        let price = match o.effect {
            Effect::Outfit(k) if gear.owns_outfit(k) => "acheté".to_owned(),
            Effect::Mask if gear.mask => "acheté".to_owned(),
            _ => format!("{} €", format_money(o.price)),
        };
        let mark = if i == selected { ">" } else { " " };
        out.push_str(&format!("{mark} {} · {price}\n", o.name));
    }
    // La police du jeu n'a pas de flèches : on écrit les touches en toutes lettres.
    out.push_str(match device {
        LastDevice::Keyboard => "\nHaut / Bas choisir · Entrée acheter · E fermer",
        LastDevice::Gamepad => "\nCroix choisir · A acheter · B fermer",
    });
    out
}

/// Titre du menu d'après le lieu.
fn title_of(stock: Stock, label: &str) -> String {
    match stock {
        Stock::Paint => "CARROSSERIE".to_owned(),
        _ => label.to_owned(),
    }
}

/// Position monde du comptoir d'une boutique.
fn counter_world() -> Vec2 {
    let c = super::world_of(COUNTER);
    Vec2::new(c.x, c.z)
}

/// Navigation et achats dans le menu ; ferme le menu si on s'éloigne ou change de lieu.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn menu_keys(
    mut keys: ResMut<ButtonInput<Action>>,
    inside: Res<Inside>,
    transition: Res<Transition>,
    client: PaintClient,
    mut menu: ResMut<ShopMenu>,
    mut money: ResMut<Money>,
    mut gear: ResMut<Gear>,
    mut estate: ResMut<Estate>,
    mut flash: ResMut<Flash>,
    mut save: MessageWriter<SaveNow>,
    player: Query<&Transform, With<Player>>,
) {
    menu.just_closed = false;
    let Some(mut m) = menu.open else {
        return;
    };
    let near = if m.stock == Stock::Paint {
        client.served()
    } else {
        inside.0.is_some()
            && player
                .single()
                .is_ok_and(|t| counter_world().distance(t.translation.xz()) <= MENU_RANGE)
    };
    if !near || transition.goal.is_some() || keys.just_pressed(Action::Interact) {
        keys.clear_just_pressed(Action::Interact);
        menu.open = None;
        menu.just_closed = true;
        return;
    }
    if keys.just_pressed(Action::Back) {
        menu.open = None;
        menu.just_closed = true;
        return;
    }
    let rows = offers(m.stock);
    if keys.just_pressed(Action::MoveDown) {
        m.selected = (m.selected + 1) % rows.len();
    }
    if keys.just_pressed(Action::MoveUp) {
        m.selected = (m.selected + rows.len() - 1) % rows.len();
    }
    if keys.just_pressed(Action::Confirm) {
        let row = &rows[m.selected];
        match purchase(row, &mut money.0, &mut gear, &mut estate) {
            Ok(Outcome::Done(msg)) => {
                flash.say(msg);
                save.write(SaveNow);
            }
            Ok(Outcome::Repaint(i)) => menu.pending_paint = Some((i, row.price)),
            Err(why) => flash.say(why),
        }
    }
    menu.open = Some(m);
}

/// Le texte du menu suit le menu, l'argent et les objets.
pub(super) fn render_menu(
    menu: Res<ShopMenu>,
    money: Res<Money>,
    gear: Res<Gear>,
    inside: Res<Inside>,
    device: Option<Res<LastDevice>>,
    mut panel: Single<&mut Visibility, With<MenuPanel>>,
    mut text: Single<&mut Text, With<MenuText>>,
) {
    let Some(m) = menu.open else {
        panel.set_if_neq(Visibility::Hidden);
        return;
    };
    panel.set_if_neq(Visibility::Inherited);
    let title = match inside.0 {
        Some(p) => title_of(m.stock, p.label),
        None => title_of(m.stock, ""),
    };
    let device = device.map_or(LastDevice::Keyboard, |d| *d);
    let s = menu_text(&title, m.stock, m.selected, money.0, &gear, device);
    if text.0 != s {
        text.0 = s;
    }
}

/// Une voiture que le peintre peut prendre, avec celui qui la conduit : ni une voiture garée du
/// décor, ni la circulation, ni la police.
type Paintable = (
    Entity,
    &'static Transform,
    &'static LinearVelocity,
    &'static Model,
    &'static VehicleHealth,
    Option<&'static DrivenBy>,
);
type OfPlayer = (
    With<Vehicle>,
    Without<Parked>,
    Without<Traffic>,
    Without<Police>,
);

/// Le client de la carrosserie : au volant devant la porte, ou à pied au comptoir avec sa voiture
/// laissée dehors.
#[derive(SystemParam)]
pub(super) struct PaintClient<'w, 's> {
    mode: Res<'w, State<PlayerMode>>,
    doors: Res<'w, Doors>,
    inside: Res<'w, Inside>,
    player: Query<'w, 's, (Entity, &'static Transform), With<Player>>,
    cars: Query<'w, 's, Paintable, OfPlayer>,
}

/// La voiture à peindre.
struct Job {
    car: Entity,
    at: Vec3,
    speed: f32,
    model: Model,
    hp: f32,
}

impl PaintClient<'_, '_> {
    /// Le joueur est-il à pied devant le comptoir de la carrosserie ?
    fn at_counter(&self, range: f32) -> bool {
        *self.mode.get() == PlayerMode::OnFoot
            && self.inside.0.is_some_and(|p| p.stock == Some(Stock::Paint))
            && self
                .player
                .single()
                .is_ok_and(|(_, t)| counter_world().distance(t.translation.xz()) <= range)
    }

    /// Le joueur est-il là où l'on peint : au comptoir, ou au volant devant la porte ?
    fn served(&self) -> bool {
        self.at_counter(MENU_RANGE)
            || *self.mode.get() == PlayerMode::Driving && self.job().is_some()
    }

    /// Au volant : sa voiture, si elle est devant une carrosserie. À l'intérieur : la voiture vide
    /// la plus proche de la porte par où il est entré.
    fn job(&self) -> Option<Job> {
        let (me, _) = self.player.single().ok()?;
        let cars = self.cars.iter();
        let (car, tf, vel, model, health, _) = if *self.mode.get() == PlayerMode::Driving {
            cars.into_iter()
                .find(|(.., d)| d.is_some_and(|d| d.0 == me))
                .filter(|(_, t, ..)| self.at_a_door(t.translation.xz()))?
        } else {
            let door = self.inside.0?.return_pos;
            let gap = |t: &Transform| t.translation.xz().distance(door);
            cars.into_iter()
                .filter(|(_, t, .., h, d)| {
                    d.is_none() && h.hp > 0.0 && gap(t) <= LEFT_OUTSIDE_RANGE
                })
                .min_by(|a, b| gap(a.1).total_cmp(&gap(b.1)))?
        };
        Some(Job {
            car,
            at: tf.translation,
            speed: vel.0.length(),
            model: *model,
            hp: health.hp,
        })
    }

    /// Ce point est-il devant une carrosserie ?
    fn at_a_door(&self, at: Vec2) -> bool {
        self.doors.0.iter().any(|s| {
            s.venue.is_some_and(|v| VENUES[v].stock == Stock::Paint)
                && s.pos.distance(at) <= BODYSHOP_RANGE
        })
    }
}

/// Au volant près de la carrosserie, ou à pied à son comptoir : invite, puis E ouvre le menu des
/// peintures.
pub(super) fn bodyshop_open(
    mut keys: ResMut<ButtonInput<Action>>,
    client: PaintClient,
    transition: Res<Transition>,
    unrest: Res<Unrest>,
    hands: Occupied,
    mut menu: ResMut<ShopMenu>,
    mut prompt: ResMut<Prompt>,
) {
    let on_foot = client.at_counter(COUNTER_RANGE);
    if transition.goal.is_some()
        || menu.open.is_some()
        || !on_foot && *client.mode.get() != PlayerMode::Driving
        || on_foot && (prompt.0.is_some() || unrest.at_gunpoint() || hands.busy())
    {
        return;
    }
    let Some(job) = client.job() else {
        if on_foot {
            prompt.0 = Some("Gare une voiture devant la porte pour la faire repeindre".to_owned());
        }
        return;
    };
    if !SPECS[job.model.spec].paintable {
        prompt.0 = Some("Carrosserie : ce modèle garde sa peinture d'origine".to_owned());
    } else if !on_foot && job.speed > BODYSHOP_SPEED {
        prompt.0 = Some("Ralentis pour entrer à la carrosserie".to_owned());
    } else if prompt.0.is_none() {
        prompt.0 = Some("E : repeindre la voiture".to_owned());
        if keys.just_pressed(Action::Interact) && !menu.just_closed {
            keys.clear_just_pressed(Action::Interact); // sinon il descendrait de voiture
            menu.open = Some(Menu {
                stock: Stock::Paint,
                selected: 0,
            });
        }
    }
}

/// Peinture payée : la voiture est repeinte et réparée. Si aucune police ne la voit, les étoiles
/// retombent (elle n'est plus reconnaissable).
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn bodyshop_apply(
    mut commands: Commands,
    mut menu: ResMut<ShopMenu>,
    mut money: ResMut<Money>,
    mut wanted: ResMut<WantedLevel>,
    mut flash: ResMut<Flash>,
    mut save: MessageWriter<SaveNow>,
    client: PaintClient,
    watchers: crate::police::Watchers,
) {
    let Some((paint, price)) = menu.pending_paint.take() else {
        return;
    };
    let Some(job) = client.job() else {
        flash.say("Il n'y a plus de voiture devant la porte");
        return;
    };
    // Même teinte sur une voiture abîmée : c'est une réparation.
    let same = job.model.paint == paint && job.hp >= VEHICLE_MAX_HP;
    if money.0 < price || same {
        flash.say(if same {
            "Elle a déjà cette peinture"
        } else {
            "Pas assez d'argent"
        });
        return;
    }
    money.0 -= price;
    commands.entity(job.car).insert(Repaint(paint));
    let seen = watchers.see(job.at);
    if wanted.stars > 0 && !seen {
        *wanted = WantedLevel::default();
        flash.say("Nouvelle peinture : la police a perdu ta trace");
    } else if wanted.stars > 0 {
        flash.say("Repeinte, mais la police te voit encore");
    } else {
        flash.say(format!(
            "Voiture réparée et repeinte : {}",
            paint_name(paint)
        ));
    }
    save.write(SaveNow);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rich() -> (u32, Gear, Estate) {
        (100_000, Gear::default(), Estate::default())
    }

    fn find(stock: Stock, name: &str) -> Offer {
        offers(stock)
            .into_iter()
            .find(|o| o.name.contains(name))
            .unwrap_or_else(|| panic!("{name} absent de {stock:?}"))
    }

    #[test]
    fn every_stock_has_offers_and_sane_prices() {
        for s in [
            Stock::General,
            Stock::Care,
            Stock::Clothes,
            Stock::Dealer,
            Stock::Arms,
            Stock::Paint,
        ] {
            let rows = offers(s);
            assert!(!rows.is_empty(), "{s:?}");
            // Seule la tenue d'origine est gratuite : on peut toujours la remettre.
            assert!(
                rows.iter()
                    .all(|o| o.price > 0 || matches!(o.effect, Effect::Outfit(0))),
                "{s:?}"
            );
        }
        assert_eq!(offers(Stock::Dealer).len(), SPECS.len());
        assert_eq!(offers(Stock::Paint).len(), palette().len());
        assert_eq!(offers(Stock::Clothes).len(), OUTFITS.len() + 1, "cagoule");
        assert!(OUTFITS.len() <= 32, "masque de bits u32");
    }

    #[test]
    fn signs_map_to_a_stock() {
        assert_eq!(stock_for("PHARMACIE"), Stock::Care);
        assert_eq!(stock_for("CHAUSSURES"), Stock::Clothes);
        assert_eq!(stock_for("BOULANGERIE"), Stock::General);
        use crate::map::shops::{BANK_COUNT, BANK_FIRST};
        for (i, s) in crate::map::shops::SIGNS.iter().enumerate() {
            if !(BANK_FIRST..BANK_FIRST + BANK_COUNT).contains(&i) {
                assert!(!offers(stock_for(s.label)).is_empty(), "{}", s.label);
            }
        }
    }

    #[test]
    fn buying_food_and_medkits_takes_money_and_fills_the_bag() {
        let (mut money, mut gear, mut estate) = rich();
        let medkit = find(Stock::Care, "Trousse");
        assert!(purchase(&medkit, &mut money, &mut gear, &mut estate).is_ok());
        assert_eq!((money, gear.medkits), (100_000 - MEDKIT_PRICE, 1));
        let pack = find(Stock::Care, "Lot");
        purchase(&pack, &mut money, &mut gear, &mut estate).expect("lot");
        assert_eq!(gear.medkits, 4);
        let meal = find(Stock::General, "Repas");
        purchase(&meal, &mut money, &mut gear, &mut estate).expect("repas");
        assert_eq!(gear.snacks, 3);
    }

    #[test]
    fn not_enough_money_changes_nothing() {
        let mut gear = Gear::default();
        let mut estate = Estate::default();
        let mut money = MEDKIT_PRICE - 1;
        let err = purchase(
            &find(Stock::Care, "Trousse"),
            &mut money,
            &mut gear,
            &mut estate,
        )
        .expect_err("trop cher");
        assert!(err.contains("manque 1 €"), "{err}");
        assert_eq!((money, gear), (MEDKIT_PRICE - 1, Gear::default()));
    }

    #[test]
    fn bag_is_capped() {
        let (mut money, mut gear, mut estate) = rich();
        gear.snacks = MAX_ITEMS - 2;
        let meal = find(Stock::General, "Repas");
        assert!(purchase(&meal, &mut money, &mut gear, &mut estate).is_err());
        assert_eq!((money, gear.snacks), (100_000, MAX_ITEMS - 2));
    }

    #[test]
    fn the_hood_is_sold_once() {
        let (mut money, mut gear, mut estate) = rich();
        let hood = find(Stock::Clothes, "Cagoule");
        purchase(&hood, &mut money, &mut gear, &mut estate).expect("cagoule");
        assert!(gear.mask && !gear.masked);
        assert_eq!(money, 100_000 - MASK_PRICE);
        assert!(purchase(&hood, &mut money, &mut gear, &mut estate).is_err());
        assert_eq!(money, 100_000 - MASK_PRICE);
    }

    #[test]
    fn outfits_are_paid_once_then_free_to_wear() {
        let (mut money, mut gear, mut estate) = rich();
        let red = find(Stock::Clothes, "rouge");
        purchase(&red, &mut money, &mut gear, &mut estate).expect("achat");
        assert_eq!(money, 100_000 - 120);
        assert_eq!(gear.outfit, 2);
        assert!(gear.owns_outfit(2));
        gear.outfit = 0;
        purchase(&red, &mut money, &mut gear, &mut estate).expect("remise");
        assert_eq!(
            (money, gear.outfit),
            (100_000 - 120, 2),
            "gratuit la 2e fois"
        );
    }

    #[test]
    fn a_car_goes_to_a_garage_with_room() {
        let (mut money, mut gear, mut estate) = rich();
        let car = &offers(Stock::Dealer)[3];
        let err = purchase(car, &mut money, &mut gear, &mut estate).expect_err("pas de planque");
        assert!(err.contains("planque"), "{err}");
        assert_eq!(money, 100_000);
        estate.buy(&crate::city::profile().estates[0].id, 9999);
        let out = purchase(car, &mut money, &mut gear, &mut estate).expect("livrée");
        assert!(matches!(out, Outcome::Done(_)));
        assert_eq!(money, 100_000 - car.price);
        assert_eq!(estate.garage.len(), 1);
        assert_eq!(estate.garage[0].paint, SPECS[3].brand);
        // Le garage du studio n'a qu'une place.
        assert!(purchase(car, &mut money, &mut gear, &mut estate).is_err());
        assert_eq!(money, 100_000 - car.price);
    }

    #[test]
    fn arms_are_sold_with_their_ammo() {
        let (mut money, mut gear, mut estate) = rich();
        let rows = offers(Stock::Arms);
        assert_eq!(
            rows.len(),
            WEAPONS.len() + WEAPONS.iter().filter(|w| w.uses_ammo).count() + 1,
            "et les crochets"
        );
        let picks = find(Stock::Arms, "Crochets");
        for _ in 0..PICKS_MAX / PICKS_PACK {
            purchase(&picks, &mut money, &mut gear, &mut estate).expect("crochets");
        }
        assert_eq!(gear.picks, PICKS_MAX);
        assert!(purchase(&picks, &mut money, &mut gear, &mut estate).is_err());
        money = 100_000;
        // Des munitions sans l'arme : refusé, rien ne change.
        assert!(purchase(&rows[WEAPONS.len()], &mut money, &mut gear, &mut estate).is_err());
        assert_eq!((money, gear.ammo), (100_000, [0; 8]));
        purchase(&rows[0], &mut money, &mut gear, &mut estate).expect("pistolet");
        assert!(gear.owns_weapon(0) && !gear.owns_weapon(1));
        assert_eq!(gear.loaded[0], WEAPONS[0].magazine_size);
        assert_eq!(gear.ammo[0], WEAPONS[0].start_ammo);
        assert_eq!(money, 100_000 - WEAPONS[0].price);
        assert!(purchase(&rows[0], &mut money, &mut gear, &mut estate).is_err());
        purchase(&rows[WEAPONS.len()], &mut money, &mut gear, &mut estate).expect("boîte");
        assert_eq!(gear.ammo[0], WEAPONS[0].start_ammo + WEAPONS[0].box_size);
        assert_eq!(money, 100_000 - WEAPONS[0].price - WEAPONS[0].box_price);
    }

    #[test]
    fn repaint_is_deferred_to_the_car_system() {
        let (mut money, mut gear, mut estate) = rich();
        let row = &offers(Stock::Paint)[1];
        assert_eq!(
            purchase(row, &mut money, &mut gear, &mut estate),
            Ok(Outcome::Repaint(1))
        );
        assert_eq!(
            money, 100_000,
            "le système prélève une fois la voiture trouvée"
        );
        let mut poor = REPAINT_PRICE - 1;
        assert!(purchase(row, &mut poor, &mut gear, &mut estate).is_err());
    }

    #[test]
    fn car_prices_scale_with_value() {
        let cheap = car_price(&SPECS[0]);
        let top = SPECS.iter().map(car_price).max().expect("catalogue");
        assert!(cheap < top);
        assert!(SPECS.iter().all(|s| car_price(s).is_multiple_of(100)));
        assert!(SPECS.iter().all(|s| car_price(s) >= s.value * 2));
    }

    #[test]
    fn menu_text_marks_the_selection_and_owned_outfits() {
        let mut gear = Gear::default();
        gear.wardrobe |= 1 << 2;
        let text = |device| menu_text("BOUTIQUE", Stock::Clothes, 2, 500, &gear, device);
        let t = text(LastDevice::Keyboard);
        let lines: Vec<&str> = t.lines().collect();
        assert!(lines[0].contains("500 €"));
        assert!(lines[2].starts_with("  "), "{}", lines[2]);
        assert!(lines[4].starts_with("> "), "{}", lines[4]);
        assert!(lines[4].contains("acheté"), "{}", lines[4]);
        assert!(t.contains("Entrée acheter"));
        assert!(text(LastDevice::Gamepad).contains("A acheter"));
    }
}
