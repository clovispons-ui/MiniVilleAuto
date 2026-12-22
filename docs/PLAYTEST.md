# Protocole de playtest

## 1. Protocole (PLAN.md §10)

| Quand | Qui | Format |
|---|---|---|
| Playtest n°1, fin S6 (M2) | 3 à 5 personnes, dont au moins 1 qui connaît Libourne | 1 session de 12 min chacun (le temps est noté par l'observateur : il n'y a plus de chrono dans le jeu), observation silencieuse, puis 5 questions |
| Playtest n°2, fin S9 | 3 à 5 **nouvelles** personnes | Même protocole, résultats comparés au n°1, vérification des 3 piliers |
| S10 | 1 ou 2 personnes | Build finale sur une machine propre : installation, lancement, crash, crédits visibles |
| Playtest n°4, fin de la phase 3 (P80, v3.0.0) | 4 à 6 personnes, dont au moins 2 qui n'ont jamais vu le jeu, **2 sur Android et 2 sur iPhone** pour la manette téléphone | 20 min de jeu libre (§2 ter) : 10 min au clavier ou à la manette physique, 10 min à la manette téléphone. Mêmes observations (§3, §4 bis) et questions de la §4 ter. Les CSV et les notes alimentent le prompt R4 |
| Playtest n°3, fin de la phase 2 (P50, v2.0.0) | 3 à 5 personnes, dont au moins 2 qui n'ont jamais vu le jeu | Monde libre : 20 min de jeu libre (§2 bis), mêmes observations et questions complétées (§3 et §4 bis). Les CSV et les notes alimentent le prompt R4 (réglages) |

Mesures tirées des CSV de télémétrie (n°3 : la télémétrie ne relève ni missions ni activités ; elles se notent à la main) : temps avant le premier vol, nombre de poursuites, taux d'évasion, arrestations, livraisons, fps minimum et moyen, blocages (touche U).
Mesures tirées des questions : notes de 1 à 5 (conduite, tension de la fuite, envie de rejouer) et reconnaissance des lieux.
Le prompt R4 transforme ensuite les CSV et les notes en réglages concrets.

### Préparation

1. `tools/package.sh` produit `dist/minivilleauto-<version>-linux-x86_64.tar.gz`.
2. Décompresser l'archive sur la machine de test, puis lancer `./minivilleauto` **depuis le dossier décompressé**.
3. Vérifier en 1 minute que le jeu tourne, puis relancer pour que le testeur démarre au début d'une session.
4. Préparer `playtests/<date>/notes.md` (modèle en §5).
5. Un testeur à la fois. Les autres ne regardent pas.

### Après chaque session

- Le CSV est dans `playtests/<date>/session_<date>_<heure>.csv`, à côté du binaire. Les heures sont en UTC.
- Il est réécrit toutes les minutes (ligne `progress`), au retour au menu principal (ligne `session_end`) et à la fermeture du jeu (ligne `quit`). Il n'y a plus de chrono ni d'écran de fin depuis P37 (monde libre).
- Noter dans `notes.md` quel fichier correspond à quel testeur (T1, T2…). Pas de nom de famille.

### Colonnes du CSV

`t,event,x,z,stars,fps,detail`. `t` est en secondes depuis le début de la session. `x` et `z` sont en mètres (position du joueur ou de sa voiture). `fps` est la valeur instantanée, ou la moyenne sur 5 s pour `fps_sample`.

| event | detail |
|---|---|
| `session_start` | |
| `theft` | `alarm=true` ou `alarm=false` |
| `stars_changed` | `0->1`, `1->2`… |
| `pursuit_start` | |
| `pursuit_end` | `escaped` ou `busted` |
| `delivery` | prix touché (€) |
| `delivery_refused` | |
| `unstuck` | touche U (dépannage) |
| `fps_sample` | `min=N` : fps de la pire image des 5 dernières secondes |
| `progress` | échantillon toutes les 60 s : `money=… deliveries=… busts=… escapes=…` |
| `session_end` | retour au menu principal, mêmes champs que `progress` |
| `quit` | jeu fermé en pleine partie (`t` = temps joué) |

## 2. Consigne lue au testeur (30 s, rien d'autre)

> Tu es à Libourne, en monde libre. Tu peux voler des voitures et les livrer au garage de recel, le cylindre vert (repéré sur la minimap). Le receleur refuse si la police te cherche : sème-la d'abord. Il commande parfois un modèle précis, avec une prime. Une arrestation te coûte 20 % de ton argent. Joue 12 minutes.
> Contrôles : ZQSD ou les flèches pour marcher et conduire, Maj pour courir, E pour monter ou descendre d'une voiture, Espace pour le frein à main, la souris pour la caméra (clique dans la fenêtre d'abord). Si tu es coincé, R te remet sur la route.
> Je ne peux plus t'aider une fois que tu as commencé. Pense à voix haute si tu veux. C'est le jeu qu'on teste, pas toi.

## 2 bis. Consigne du playtest n°3 (monde libre, 20 min)

> Tu es à Libourne, en monde libre, de jour. Fais ce que tu veux : te balader, voler des voitures, entrer dans les boutiques, acheter une arme, braquer, fuir la police, ou suivre l'histoire (les personnages marqués d'un « ! » jaune sur la minimap te donnent des missions). Le téléphone (touche P) propose des activités : course, livraison, taxi. Ton argent et ta partie sont sauvegardés.
> Contrôles : ZQSD ou les flèches pour marcher et conduire, Maj pour courir, E pour monter, descendre, parler, entrer, Espace pour le frein à main, clic droit pour viser et clic gauche pour tirer ou frapper, 1 à 3 pour les armes, la souris pour la caméra (clique dans la fenêtre d'abord). R te remet sur la route si tu es coincé, M ouvre la carte.
> Je ne peux plus t'aider une fois que tu as commencé. Pense à voix haute. C'est le jeu qu'on teste, pas toi.

À noter en plus pour le n°3, avec le chrono de l'observateur :

- Ce qu'il fait dans les 5 premières minutes (se balader, voler, parler à quelqu'un) et s'il remarque le « ! » jaune tout seul.
- Le moment où il comprend le téléphone, et l'activité qu'il choisit en premier.
- Les 3 premières missions : lance-t-il, comprend-il l'objectif, rate-t-il, recommence-t-il, abandonne-t-il ? Lit-il les sous-titres ?
- Les combats : trouve-t-il l'armurerie, comprend-il la visée, meurt-il, comprend-il où il se réveille ?
- Les poursuites à 3 étoiles ou plus : comprend-il les barrages, l'hélicoptère ? Sème-t-il la police ?
- Les saccades visibles : la nuit, sous la pluie, en ville dense, en voiture rapide.
- Un test à part, sur 2 ou 3 testeurs : fermer le jeu en cours de partie, le relancer, vérifier que l'argent et la position sont revenus.

## 3. Ce que j'observe, sans aider

Je ne réponds à aucune question pendant la partie (« Je te dirai après »). Je note avec le chrono du jeu :

- le temps avant de comprendre comment voler une voiture, et avant le premier vol ;
- s'il trouve le garage seul, et comment (distance affichée, cylindre, hasard) ;
- les moments de confusion : il s'arrête, tourne en rond, relit les contrôles, demande de l'aide ;
- les blocages (mur, voiture coincée) et s'il pense à R ;
- les réactions à voix haute : rire, juron, « c'est où ça ? », « je reconnais » ;
- les poursuites : est-ce qu'il fuit, se cache, fonce dans la police ? Est-ce qu'il comprend les étoiles ?
- les saccades visibles et l'endroit où elles arrivent ;
- ce qu'il fait à l'écran de fin : il relance seul, ou il lâche le clavier.

## 4. Les 5 questions de fin

1. Conduite : note de 1 à 5. Pourquoi ?
2. Tension de la fuite : note de 1 à 5. Pourquoi ?
3. Envie de rejouer : note de 1 à 5.
4. « Où étais-tu quand… ? » Je choisis 2 ou 3 moments notés pendant la partie (premier vol, arrestation, livraison) et je demande le lieu réel (nom de rue, place, bâtiment). Je compare avec la position `x,z` du CSV.
5. « Qu'est-ce qui t'a frustré ? »

### Questions supplémentaires du n°3 (monde libre)

6. Ville : « La ville te paraît-elle vivante ? » Note de 1 à 5, et ce qui manque.
7. Histoire : « Qui est Valmont, et que voulait-il ? » (a-t-il suivi les sous-titres ?)
8. Missions : laquelle était la meilleure, laquelle la plus pénible, et pourquoi ?
9. Activités : course, livraison, taxi, laquelle rejouerait-il ? La récompense est-elle juste ?
10. Combat : le tir, la visée, la mort : note de 1 à 5 et ce qui gêne.
11. Qu'aurait-il envie de faire que le jeu ne permet pas ?

## 5. Modèle de `playtests/<date>/notes.md`

```markdown
# Playtest n°X — <date>

Build : minivilleauto-<version> · Machine : <CPU / GPU> · Résolution : <…>

## T1 — connaît Libourne : oui / non · joue aux jeux vidéo : jamais / parfois / souvent

CSV : session_<date>_<heure>.csv

### Observations (temps de jeu → ce qui se passe)

- 00:40 — …
- 02:15 — …

### Réponses

| Question | Réponse |
|---|---|
| Conduite (1-5) | |
| Tension de la fuite (1-5) | |
| Envie de rejouer (1-5) | |
| Où étais-tu quand… ? | moment : … · réponse : … · vrai lieu : … |
| Frustrations | |

### Citations marquantes

- « … »

## Synthèse (après tous les testeurs)

| | T1 | T2 | T3 | T4 | T5 |
|---|---|---|---|---|---|
| Premier vol (s) | | | | | |
| Poursuites / évasions / arrestations | | | | | |
| Livraisons | | | | | |
| fps moyen / min | | | | | |
| Touche R | | | | | |
| Notes conduite / fuite / rejouer | | | | | |
| Ville vivante / combat (1-5) | | | | | |
| Missions finies / activités faites | | | | | |
| Lieux reconnus | | | | | |

### 3 problèmes prioritaires pour R4

1. …
2. …
3. …
```

## 6. Playtest n°4 (phase 3, v3.0.0)

### Matériel
- Archive `dist/minivilleauto-3.0.0-linux-x86_64.tar.gz` décompressée sur une machine propre (voir « Préparation »).
- Un téléphone Android (Chrome) et un iPhone (Safari), sur le même Wi-Fi que le PC. Sur le PC : `sudo apt install qrencode` (facultatif, pour le QR code) et `sudo ufw allow from 192.168.1.0/24 to any port 8765 proto tcp`, **lancés par l'humain**.
- Un testeur à la fois ; un deuxième écran ou le téléphone du testeur montrant `K` (panneau d'appairage) n'est pas nécessaire : l'observateur affiche le QR code.

### Déroulé (par testeur, 25 min)
1. 2 min : l'observateur lance `python3 tools/phone_pad.py` puis le jeu ; le testeur scanne le QR code, accepte le certificat, touche « Commencer », tourne le téléphone en paysage. **Noter le temps jusqu'à « Téléphone connecté »** et les blocages (certificat refusé, iPhone sans inclinaison, page non tournée).
2. 10 min : jeu libre au clavier ou à la manette physique (consigne §2 ter).
3. 10 min : jeu libre à la manette téléphone, à pied puis en voiture (inclinaison **et** glissé sur le volant).
4. 3 min : questions de la §4 ter.

### Consigne lue au testeur (§2 ter)
> Tu es dans une ville en monde libre, de jour. Fais ce que tu veux : te balader, voler des voitures, entrer dans les boutiques, tirer, fuir la police, suivre l'histoire (les « ! » jaunes). Ensuite tu joueras avec ton téléphone comme manette. Je ne peux plus t'aider une fois que tu as commencé. Pense à voix haute. C'est le jeu qu'on teste, pas toi.

### À observer en plus
- Manette téléphone : temps d'appairage, retards ressentis, dérive de l'inclinaison (Android et iPhone), vibration (Android seulement), perte de connexion (« Téléphone déconnecté »).
- Rendu : fps moyen et minimum (colonne `fps` du CSV), moments où la résolution dynamique baisse (ligne de log `Résolution dynamique`), flou visible, scintillement, artefacts.
- Ville vivante (P78) : le trafic se range-t-il pour la sirène ? la police est-elle équitable ? les parapluies et groupes de piétons sont-ils remarqués ?
- Son (P79) : l'écho des tirs, la musique de poursuite qui monte avec les étoiles, les sirènes ; rien ne doit couvrir les cris ou la radio.
- Mise en scène : monter en voiture, mort et arrestation, titre, pause, chargement.

### Questions (§4 ter)
Notes de 1 à 5 : conduite, tir, manette téléphone, beauté de l'image, ambiance sonore, envie de rejouer. Puis : « Qu'est-ce qui t'a le plus surpris ? », « Qu'est-ce qui t'a le plus agacé ? », « Quel appareil as-tu préféré pour conduire ? ».

### Synthèse et suite
Remplir le tableau de synthèse du §5 (ajouter les colonnes : appairage (s), plateforme du téléphone, note manette, fps min). Les trois problèmes prioritaires vont au prompt R4 ; l'humain valide les réglages avant que Claude les applique. La version 3.0.0 est déjà publiée sous réserve : les corrections validées partent en 3.0.1.
