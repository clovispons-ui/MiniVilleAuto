# MiniVilleAuto — plan d'exécution (version solo)

Dernière révision : 15/12/2026.

## 0. Contraintes réelles et verdict

| Contrainte | Valeur |
|---|---|
| Équipe | 1 humain (débutant Rust) + Claude Code (Opus 5.5) qui écrit le code |
| Temps | ~10 h/semaine × 10 semaines ≈ **100 h**, relecture et tests compris |
| Machine cible | Intel Iris Xe (GPU intégré), Linux, Vulkan |
| Assets | CC0 autorisés (Kenney, Quaternius, ambientCG, Poly Haven) |
| Stack | Rust, Bevy 0.20.1, avian3d 0.8.0 (compatibilité vérifiée sur crates.io) |

**Verdict.** Le MVP initial (conduite, marche, police, façades procédurales, repères modélisés) n'est pas réaliste en 100 h pour un débutant Rust. Rust et Bevy restent : aucun blocage majeur ne justifie d'en changer à ce stade. Voici les coupes :

1. **Emprises des bâtiments tirées de la BD TOPO, pas d'OSM.** Le WFS IGN renvoie 4 392 bâtiments dans la zone, avec une hauteur pour 99,9 % d'entre eux. La jointure OSM ↔ BD TOPO disparaît : c'était l'étape la plus risquée du pipeline. OSM sert aux routes, aux noms et aux repères. L'eau vient aussi de la BD TOPO (`surface_hydrographique` : 4 polygones entiers, au lieu de fragments OSM à recoller).
2. **Physique « 2D en 3D ».** Le terrain est plat, donc Y et le roulis/tangage sont verrouillés. Pas de suspension ni de collider de sol. La voiture est une boîte arcade.
3. **Façades = une texture CC0 répétée**, UV en coordonnées monde et teinte par bâtiment. Pas de géométrie procédurale de façade.
4. **Repères = matériau distinct + éléments simples générés** (flèche de l'église). Pas de modélisation Blender.
5. **Recherche plafonnée à 3 étoiles**, IA police simple (graphe routier de loin, poursuite directe de près).
6. **Sens uniques non imposés** (voir §2).
7. **M1 réduit à l'essentiel** : blocs gris extrudés, rubans de route, voiture-boîte, joueur-capsule.

## 1. Pitch et piliers

**Pitch.** Libourne, la nuit : vole les voitures garées dans les ruelles de la bastide et livre-les au receleur des quais avant la fin du chrono. Chaque vol peut alerter la police, et il faut la semer dans les vraies rues de la ville.

| Pilier | Vérifiable en playtest si… |
|---|---|
| « Je reconnais Libourne » | ≥ 3 testeurs sur 4 qui connaissent la ville situent la place Abel-Surchamp ou les quais en moins de 2 min, sans aide. |
| « Conduire dans la bastide est fun » | Note de conduite ≥ 4/5 en moyenne, et moins d'un blocage de véhicule par session. |
| « La fuite est tendue mais gagnable » | 40 à 70 % des poursuites se finissent par une évasion. Durée médiane d'une poursuite : 30 à 120 s. |

## 2. Boucles de jeu

**Boucle de 30 s.** Repérer une voiture garée → la voler (touche E). Une alarme peut se déclencher → foncer dans les ruelles. Si la police arrive, casser la ligne de vue pour la semer → livrer la voiture au garage de recel (marqueur au sol) → encaisser.

**Boucle de session (12 min).** Une « nuit » dure 12 minutes. Le joueur enchaîne vols et livraisons pour maximiser son butin. La valeur d'une voiture dépend de son modèle. Un garage refuse la livraison tant que le joueur est recherché : il faut d'abord semer la police. Une arrestation coûte 50 % du butin et la voiture, puis le joueur réapparaît devant le commissariat. Fin de nuit : écran de score et meilleur score local.

**Crimes qui déclenchent la recherche (MVP) :**

| Crime | Effet |
|---|---|
| Vol de voiture garée | Alarme 1 fois sur 2 → 1 étoile. Si une police voit le vol (≤ 60 m, ligne de vue) → 1 étoile garantie. |
| Collision avec une voiture de police | Minimum 1 étoile, +1 si déjà recherché (max 3). |
| Fuite prolongée | +1 étoile toutes les 45 s passées en vue d'une police (max 3). |

**Décroissance.** Si aucune police n'a de ligne de vue pendant 15 s × niveau, on perd 1 étoile.
**Arrestation.** En voiture : vitesse < 2 m/s avec une police à moins de 5 m pendant 2 s. À pied : une police à moins de 4 m.

**Sens uniques.** Le jeu ne les impose pas : on peut rouler à contresens, c'est un GTA. La donnée `oneway` est conservée dans le graphe. « Si le temps le permet » : rouler à contresens sous les yeux d'une police donne 1 étoile. La police ignore les sens uniques (elle roule sirène allumée).

## 3. Scope

| MVP (M2, fin S6) | Si le temps le permet (M3) | Hors scope |
|---|---|---|
| Map BD TOPO extrudée + routes OSM + eau + bords | Façades texturées, toits à deux pans pour les bâtiments rectangulaires | Trafic, piétons PNJ |
| Conduite arcade, collisions bâtiments/voitures | Modèles CC0 de voitures (Kenney Car Kit) | Missions scénarisées |
| Marche, monter/descendre d'un véhicule | Personnage CC0 animé | Armes, combat |
| Caméra 3e personne qui ne traverse pas les murs | Repères : flèche de Saint-Jean-Baptiste, hôtel de ville, gare | Multijoueur |
| Voitures garées volables | Audio : moteur, sirène, chocs (CC0) | Dégâts visuels des véhicules |
| Recherche 0–3 étoiles, police qui poursuit et arrête | Contresens puni, minimap | Cycle jour/nuit, météo |
| Session 12 min, garage, score, écran de fin | Menu, pause, options de qualité | Sauvegarde de progression |
| Attribution OSM/IGN affichée | Télémétrie de playtest en CSV | Windows, macOS |

## 4. Pipeline de la map

**Choix : données préparées hors ligne, géométrie construite au démarrage.**

1. `tools/fetch_data.sh` (lancé rarement) télécharge deux snapshots, commités dans `data/raw/` :
   - OSM : `highway` et repères (`amenity=police|townhall|place_of_worship`, `railway=station`, `place=square`), au format de l'API OSM (nœuds + ways). Source 1 : Overpass, en panne le 15/12. Source 2, vérifiée le 15/12 : l'API principale `map.json` sur la bbox (795 ways highway).
   - WFS IGN : `BDTOPO_V3:batiment` et `BDTOPO_V3:surface_hydrographique` en GeoJSON, paginés (`STARTINDEX`, `SORTBY=cleabs`).
   - Dernier recours pour les routes, si OSM est inaccessible : `BDTOPO_V3:troncon_de_route` (772 tronçons vérifiés, `sens_de_circulation`, 642 nommés).
   - Zone de données = zone jouable + ~150 m de marge (lon -0.2520 à -0.2340, lat 44.9087 à 44.9213). Les bâtiments de la marge habillent l'horizon derrière les murs invisibles.
2. `mapgen` (crate Rust sans Bevy) lit les snapshots et écrit `assets/map/libourne.json` (commité). Étapes :
   - Projection équirectangulaire locale autour de (lon -0.2430, lat 44.9150), en mètres. Pas de `proj` (dépendance C).
   - Bâtiments : MultiPolygon → polygones avec cours intérieures. Suppression des emprises de moins de 4 m², simplification à 0,2 m, sens des sommets normalisé.
   - Hauteur des murs = `hauteur`, ou 7 m si absente. Hauteur de toit = `altitude_maximale_toit - altitude_minimale_sol - hauteur`, bornée entre 0 et 6 m, 2 m si absente.
   - Routes : polylignes avec largeur par type (`lanes` × 3 m si présent, sinon 8 m pour primary/secondary/tertiary, 6 m pour residential/unclassified, 4 m pour service/living_street), nom, `oneway`.
   - Graphe routier (étape P10) : nœuds = extrémités et sommets partagés par ≥ 2 voies ; arêtes = longueur, nom, sens.
   - Eau découpée sur la bbox. Repères : position, type, nom.
   - Points de jeu : commissariat (`amenity=police`), garage de recel (un point des quais choisi à la main), point d'apparition (place Abel-Surchamp).
3. Le jeu charge le JSON au démarrage :
   - Bâtiments assignés à un **chunk de 100 m** selon leur centroïde. Murs (quads) + toit (earcut) fusionnés en **un mesh par chunk et par matériau**, soit environ 130 chunks et moins de 400 draw calls.
   - **Sol** : un grand plan beige « pierre » qui sert aussi de trottoir. **Routes** : rubans d'asphalte à y = 0,02 m. Pas de trottoirs modélisés : le sol clair entre route et façade en tient lieu.
   - **Quais et eau** : plan d'eau à y = -1,5 m, bord de quai = paroi verticale.
   - **Collisions** : un collider trimesh statique des murs par chunk (avian). Murs invisibles le long de l'eau et des bords de la zone jouable. CCD activée sur les voitures.
   - **Bords est et sud** : murs invisibles, barrières de chantier sur les routes coupées, brouillard à environ 200 m.
   - **Repères** : matériau distinct, plus une flèche pyramidale générée sur l'église (M3).
4. **Façades (M3)** : texture CC0 répétée avec UV en mètres (u = longueur de mur / 4 m, v = hauteur / 3 m). Rangée de rez-de-chaussée distincte dans l'atlas. Teinte « pierre blonde » variée par un hash de l'identifiant du bâtiment.
5. **Toits (M3)** : toit à deux pans si l'emprise remplit au moins 90 % de son rectangle orienté. Sinon, toit plat couleur tuile avec une petite corniche.
6. **Attribution** : texte permanent « © OpenStreetMap contributors (ODbL) · BD TOPO® IGN (Licence Ouverte 2.0) », écran de crédits, `assets/CREDITS.md`, données dérivées sous ODbL.

**Plan B de la map** (si l'extrusion maison bloque) : un mesh par bâtiment sans fusion et sans cours intérieures (extrusion la plus simple possible), puis fusion plus tard. En dernier recours : export glTF par OSM2World, à tester avant d'y compter (les hauteurs BD TOPO n'y sont pas).

## 5. Crates (vérifiées sur crates.io le 15/12/2026)

| Besoin | Choix | Alternative | Compatibilité Bevy 0.20 | Raison du choix |
|---|---|---|---|---|
| Physique | **avian3d 0.8.0** | bevy_rapier3d 0.37.0 | Les deux dépendent de bevy ^0.20 | API 100 % ECS (composants), plus lisible pour un débutant |
| Lecture OSM | **serde_json** (JSON de l'API OSM, même format via Overpass) | osmpbf | Sans Bevy | Zone minuscule, pas besoin de PBF |
| Lecture BD TOPO | **serde_json** (GeoJSON du WFS) | GeoPackage + rusqlite | Sans Bevy | Pas de GDAL, pas de fichier de plusieurs Go |
| Géométrie 2D | geo 0.34 + earcut 0.4 | — | Sans Bevy | Simplification, aire, clipping, triangulation |
| Graphe routier | petgraph 0.8 | pathfinding | Sans Bevy | A* intégré |
| Inspecteur | **bevy-inspector-egui 0.38.0** | bevy_dev_tools intégré | bevy ^0.20.0 | Édition des réglages en direct |

## 6. Architecture

Un crate `game` avec un plugin par dossier. Le contrat partagé est dans `src/core.rs`, posé dès P05. Il n'évolue que par ajouts.

| Élément | Type | Produit par | Lu par |
|---|---|---|---|
| `AppState { Loading, Playing, Paused, SessionEnd }` | State | map, session | tous |
| `PlayerMode { OnFoot, Driving }` | State | player | caméra, hud, police |
| `Player`, `Vehicle { kind, value }`, `Parked`, `Stolen`, `Police`, `DrivenBy(Entity)` | Component | player, vehicle, police | tous |
| `MapData` (bâtiments, routes, eau, repères, points de jeu) | Resource | map | vehicle, police, session |
| `RoadGraph` | Resource | map | police, vehicle (stationnement) |
| `WantedLevel { stars, seen_timer, escalate_timer }` | Resource | police | hud, session |
| `SessionScore`, `SessionClock` | Resource | session | hud |
| `CrimeCommitted { kind, pos }` | Message | vehicle, player | police |
| `EnterVehicleRequest`, `ExitVehicleRequest` | Message | player | vehicle |
| `PlayerBusted`, `CarDelivered { value }` | Message | police, session | session, hud |
| `GameSet { Input, Simulation, Ai, Ui }` | SystemSet | core | tous |

| Plugin | Contenu |
|---|---|
| `MapPlugin` | chargement JSON, meshes par chunk, colliders, eau, bords, repères, éclairage, brouillard |
| `VehiclePlugin` | contrôleur arcade, voitures garées, vol → `CrimeCommitted` |
| `PlayerPlugin` | joueur à pied, monter/descendre, caméra 3e personne avec ressort anti-murs |
| `PolicePlugin` | `WantedLevel`, ligne de vue, apparition, IA (A* puis poursuite), arrestation |
| `HudPlugin` | étoiles, chrono, butin, fps, attribution, menus |
| `SessionPlugin` | chrono, garage, score, écran de fin, télémétrie |

## 7. Roadmap

| Jalon | Semaine | Prompts | Critère de sortie vérifiable |
|---|---|---|---|
| M0 setup | S1 | P01–P04 | CI verte sur GitHub. `cargo run -p mapgen` produit `libourne.json` avec ≥ 4 000 bâtiments et ≥ 300 routes. Tests verts. |
| **M1 tranche verticale** | fin S2 | P05–P07 | En `--release` sur l'Iris Xe : on conduit une voiture-boîte sur une vraie rue de la bastide, on en descend, on marche, on remonte. ≥ 30 fps. |
| Consolidation | S3–S4 | P08–P12 | ≥ 45 fps moyens. Caméra sans traversée de murs. Bords fermés. Vol → étoiles visibles. |
| **M2 MVP** | fin S6 | P13–P16 | Une session complète de 12 min : vols, poursuites, évasion ou arrestation, livraisons, écran de score. Playtest n°1 fait. |
| M3 polish + playtests | S7–S10 | P17–P25 | Piliers mesurés au playtest n°2. Build release livrable avec crédits. |

**Critère d'abandon de M1 (fin S2).** Test : le critère M1 ci-dessus, fait par l'humain.

- **Échec dû à la map** (rendu, extrusion) → plan B de la map (§4). M1 repoussé à fin S3. On supprime P18 (toits) et P21 (repères).
- **Échec dû à Bevy ou avian** (plus de 6 h perdues sur des erreurs d'API) → contrôleur de voiture cinématique maison, sans avian (collisions cercle contre segments de murs en 2D). M1 repoussé à fin S3. On supprime P17–P18.
- **Toujours pas de M1 fin S3** → blocage majeur justifié : passage à Godot 4 (GDScript), plus rapide à itérer pour un débutant. `mapgen` est gardé et exporte en glTF. Les semaines S4–S10 sont replanifiées sur le même MVP.

## 8. Workflow solo avec Claude Code

- Un prompt de `docs/PROMPTS.md` = une session Claude Code = une branche `pNN-sujet`.
- Ouvre une **nouvelle session** pour chaque prompt. Le contexte passe par `CLAUDE.md`, `docs/PLAN.md` et `docs/PROGRESS.md`, pas par l'historique.
- 400 lignes de diff maximum par prompt. Au-delà, Claude doit proposer un découpage.
- **Revue humaine obligatoire** : lire le résumé « Comment ça marche », lancer le jeu, suivre « À tester toi-même ». Si tu ne sais pas expliquer le diff à voix haute, envoie le prompt R3 avant de merger.
- Merge sur `main` seulement quand les critères d'acceptation passent (prompt R5). Intégration continue : `main` reste toujours jouable.
- Cadence : 2 à 3 prompts par semaine, environ 3 h chacun relecture comprise. Il reste environ 20 h de marge.

## 9. Definition of Done d'un prompt

1. Les critères d'acceptation du prompt sont vérifiés par l'humain, en jeu.
2. `cargo fmt`, `clippy -D warnings` et `cargo test` passent en local. La CI est verte après le push.
3. Toute logique pure nouvelle a au moins un test unitaire.
4. `docs/PROGRESS.md` est à jour (fait, reste, problèmes connus, réglages).
5. Aucune nouvelle dépendance non validée. Aucun fichier hors du périmètre modifié sans le dire.
6. Le jeu en `--release` tient toujours ≥ 30 fps sur l'Iris Xe.
7. L'humain sait expliquer en 3 phrases ce que fait le changement.

## 10. Playtests

| Quand | Qui | Format | Mesures |
|---|---|---|---|
| Fin S6 (M2) | 3–5 personnes (camarades), dont ≥ 1 qui connaît Libourne | 1 session de 12 min chacun, observation silencieuse, puis 5 questions | Télémétrie : temps avant le premier vol, nombre de poursuites, taux d'évasion, nombre d'arrestations, livraisons, fps min/moyen, blocages (touche R utilisée). Notes de 1 à 5 : conduite, tension de la fuite, envie de rejouer. Reconnaissance des lieux. |
| Fin S9 | 3–5 **nouvelles** personnes | Même protocole | Mêmes mesures, comparées au n°1. Vérification des 3 piliers. |
| S10 | 1–2 personnes | Test de la build finale sur une machine propre | Installation, lancement, crash, crédits visibles. |

Le prompt R4 transforme les CSV de télémétrie et tes notes en réglages concrets.

## 11. Top 5 des risques

| Risque | Signe d'alerte précoce | Plan B |
|---|---|---|
| API Bevy 0.20 / avian 0.8 postérieures aux connaissances du modèle → code qui ne compile pas | Plus de 3 échecs de compilation sur la même API dans une session | Prompt R1 (diagnostic sur la source locale). Si plus de 6 h perdues au total : contrôleur maison sans avian (§7). |
| Débutant Rust → relecture superficielle, dette invisible | Tu ne sais pas expliquer un diff mergé | Diffs plus petits, prompt R3, plus de tests. Pas de merge sans explication. |
| Performance de l'Iris Xe | < 30 fps en `--release` dès P05 ou P08 | Brouillard plus proche (150 m), ombres coupées, chunks lointains masqués, rendu en 900p. |
| Voitures coincées dans les ruelles (géométrie BD TOPO qui déborde sur la chaussée, CCD) | > 1 blocage par session au playtest, ou dès P06 | Colliders de murs rétrécis de 0,3 m, touche R « débloquer », routes élargies dans `mapgen`. |
| Retard cumulé (10 h/semaine) | M1 pas atteint fin S2, ou plus d'un prompt de retard en fin de semaine | Critère d'abandon (§7). Coupes dans l'ordre : P21, P22, P20, P18, P17. |

Hors top 5 mais suivi : panne d'Overpass (données commitées, API OSM principale en secours vérifié), licences (CC0 uniquement, crédits tenus à jour).
