use bevy::animation::{AnimatedBy, AnimationTargetId};
use bevy::prelude::*;
use bevy::world_serialization::WorldAsset;

pub(crate) const MALE_MODEL: &str = "models/characters/male/Superhero_Male_FullBody.gltf";
pub(crate) const FEMALE_MODEL: &str = "models/characters/female/Superhero_Female_FullBody.gltf";
const ANIMATION_MODEL: &str = "models/characters/UAL1_Standard.glb";

/// Demi-tour autour de Y à appliquer au modèle : les personnages glTF regardent vers +Z,
/// alors que le jeu (comme Bevy) prend -Z comme avant. Sans lui, ils marchent à reculons.
pub(crate) const MODEL_FACING: Quat = Quat::from_xyzw(0.0, 1.0, 0.0, 0.0);

#[derive(Resource, Clone)]
pub(crate) struct CharacterLibrary {
    pub(crate) male: Handle<WorldAsset>,
    pub(crate) female: Handle<WorldAsset>,
    pub(crate) graph: Handle<AnimationGraph>,
    pub(crate) idle: AnimationNodeIndex,
    pub(crate) walk: AnimationNodeIndex,
    pub(crate) jog: AnimationNodeIndex,
    pub(crate) sprint: AnimationNodeIndex,
    pub(crate) death: AnimationNodeIndex,
    pub(crate) punch_jab: AnimationNodeIndex,
    pub(crate) punch_cross: AnimationNodeIndex,
    pub(crate) sword_attack: AnimationNodeIndex,
    pub(crate) pistol_aim: AnimationNodeIndex,
    pub(crate) pistol_shoot: AnimationNodeIndex,
    pub(crate) driving: AnimationNodeIndex,
    pub(crate) talking: AnimationNodeIndex,
    pub(crate) hit_chest: AnimationNodeIndex,
    pub(crate) hit_head: AnimationNodeIndex,
}

impl Default for CharacterLibrary {
    fn default() -> Self {
        let root = AnimationGraph::new().root;
        Self {
            male: default(),
            female: default(),
            graph: default(),
            idle: root,
            walk: root,
            jog: root,
            sprint: root,
            death: root,
            punch_jab: root,
            punch_cross: root,
            sword_attack: root,
            pistol_aim: root,
            pistol_shoot: root,
            driving: root,
            talking: root,
            hit_chest: root,
            hit_head: root,
        }
    }
}

pub(crate) fn load_character_library(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let clip = |index| assets.load(GltfAssetLabel::Animation(index).from_asset(ANIMATION_MODEL));
    let (graph, nodes) = AnimationGraph::from_clips([
        clip(9),
        clip(42),
        clip(13),
        clip(36),
        clip(4),
        clip(25),
        clip(24),
        clip(39),
        clip(19),
        clip(23),
        clip(5),
        clip(10),
        clip(7),
        clip(8),
    ]);
    commands.insert_resource(CharacterLibrary {
        male: assets.load(GltfAssetLabel::Scene(0).from_asset(MALE_MODEL)),
        female: assets.load(GltfAssetLabel::Scene(0).from_asset(FEMALE_MODEL)),
        graph: graphs.add(graph),
        idle: nodes[0],
        walk: nodes[1],
        jog: nodes[2],
        sprint: nodes[3],
        death: nodes[4],
        punch_jab: nodes[5],
        punch_cross: nodes[6],
        sword_attack: nodes[7],
        pistol_aim: nodes[8],
        pistol_shoot: nodes[9],
        driving: nodes[10],
        talking: nodes[11],
        hit_chest: nodes[12],
        hit_head: nodes[13],
    });
}

pub(crate) fn add_animation_targets(
    root: Entity,
    commands: &mut Commands,
    children: &Query<&Children>,
    names: &Query<&Name>,
) -> Option<Entity> {
    let animator = children.iter_descendants(root).find(|&entity| {
        names
            .get(entity)
            .is_ok_and(|name| name.as_str() == "Armature")
    })?;
    commands.entity(animator).insert(AnimationPlayer::default());
    add_target_branch(
        animator,
        animator,
        commands,
        children,
        names,
        &mut Vec::new(),
    );
    Some(animator)
}

fn add_target_branch(
    entity: Entity,
    animator: Entity,
    commands: &mut Commands,
    children: &Query<&Children>,
    names: &Query<&Name>,
    path: &mut Vec<Name>,
) {
    let Ok(name) = names.get(entity) else {
        error!("Le squelette d’un personnage CC0 contient un nœud sans nom");
        return;
    };
    path.push(name.clone());
    commands.entity(entity).insert((
        AnimationTargetId::from_names(path.iter()),
        AnimatedBy(animator),
    ));
    if let Ok(branch) = children.get(entity) {
        for child in branch.iter() {
            add_target_branch(child, animator, commands, children, names, path);
        }
    }
    path.pop();
}

pub(crate) fn load_scene(female: bool, library: &CharacterLibrary) -> Handle<WorldAsset> {
    if female {
        library.female.clone()
    } else {
        library.male.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_facing_turns_gltf_front_to_game_front() {
        // L'avant du glTF (+Z) doit devenir l'avant du jeu (-Z), sans toucher au haut.
        assert!((MODEL_FACING * Vec3::Z).distance(Vec3::NEG_Z) < 1e-6);
        assert!((MODEL_FACING * Vec3::Y).distance(Vec3::Y) < 1e-6);
    }
}
