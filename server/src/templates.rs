//! Looks up one record in the game's rules files, without revealing content the
//! game still keeps secret from the player.
//!
//! A name that matches only secret records gets the same answer as a name that
//! matches nothing. A shown record has only the fields listed here, and its
//! references to secret records are replaced.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::campaign::player;
use crate::contract::Snapshot;
use crate::effects;
use crate::mission_texts;
use crate::research;
use crate::traits;
use TemplateType::{HabModule, Mission, Project, Tech, Trait};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateType {
    Tech,
    Project,
    HabModule,
    Mission,
    Trait,
}

impl TemplateType {
    /// Those that others refer to. No record of these types names a trait, but
    /// traits have names such as `Government`, which means something else there.
    const LINKED: [Self; 4] = [Tech, Project, HabModule, Mission];

    /// The game's name for the type, which its files are named after.
    fn game_name(self) -> &'static str {
        match self {
            Tech => "TITechTemplate",
            Project => "TIProjectTemplate",
            HabModule => "TIHabModuleTemplate",
            Mission => "TIMissionTemplate",
            Trait => "TITraitTemplate",
        }
    }

    fn file_name(self) -> String {
        format!("{}.json", self.game_name())
    }

    fn noun(self) -> &'static str {
        match self {
            Tech => "tech",
            Project => "project",
            HabModule => "module",
            Mission => "mission",
            Trait => "trait",
        }
    }

    /// The fields shown besides the names: what the player can learn from the
    /// game's screens and advice needs. A list, so that a field added by a game
    /// update stays out until someone decides.
    ///
    /// Left out on purpose: objectives, milestones and granted orgs name story
    /// steps, and `AI_*` fields can say what a redacted reference beside them is.
    fn fields(self) -> &'static [&'static str] {
        match self {
            Tech => &["techCategory", "researchCost", "prereqs", "effects"],
            Project => &[
                "techCategory",
                "researchCost",
                "prereqs",
                "altPrereq0",
                "effects",
                "repeatable",
                "oneTimeGlobally",
                "resourcesGranted",
            ],
            HabModule => &[
                "tier",
                "habType",
                "coreModule",
                "onePerHab",
                "automated",
                "mine",
                "power",
                "crew",
                "incomeMoney_month",
                "incomeInfluence_month",
                "incomeOps_month",
                "incomeResearch_month",
                "incomeVolatiles_month",
                "incomeMetals_month",
                "incomeNobles_month",
                "incomeFissiles_month",
                "incomeAntimatter_month",
                "incomeExotics_month",
                "missionControl",
                "controlPointCapacity",
                "buildTime_Days",
                "baseMass_tons",
                "weightedBuildMaterials",
                "supportMaterials_month",
                "miningModifier",
                "constructionTimeModifier",
                "techBonuses",
                "allowsResupply",
                "allowsShipConstruction",
                "spaceCombatModule",
                "specialRules",
                "specialRulesValue",
                "requiredProjectName",
                "upgradesFromName",
                "unlocksProjectName",
            ],
            Mission => &["cost", "target", "resolutionMethod"],
            // What `fullTraitSummary` shows. Not `upgradesFrom` or `projectDataName`:
            // they name traits and projects that the player may not have met.
            Trait => &[
                "description",
                "attribute_changes",
                "priority_bonuses",
                "special_rule",
                "augmentation_xp_cost",
                "techBonuses",
                "incomeMoney",
                "incomeInfluence",
                "incomeOps",
                "incomeBoost",
                "incomeResearch",
                "incomeProjects",
                "detection",
                "missionsGrantedNames",
                "restrictedMissionNames",
                "cannot_go",
            ],
        }
    }
}

/// The fields shown inside those of `TemplateType::fields`, at any depth.
const NESTED_FIELDS: [&str; 20] = [
    // Resources granted, tech bonuses and mission costs.
    "resource",
    "resourceType",
    "value",
    "category",
    "bonus",
    // Build and support materials.
    "money",
    "boost",
    "water",
    "volatiles",
    "metals",
    "nobleMetals",
    "fissiles",
    "antimatter",
    "exotics",
    // How a mission is resolved.
    "$type",
    "attackingModifiers",
    "defendingModifiers",
    "attackerAttribute",
    "defenderAttribute",
    "flatModifier",
];

/// The class names (`$type`) shown, without their `TIMission` prefix: those the
/// ordinary missions use, except for six that tell of an alien nation,
/// xenoforming, pherocytes, captured aliens or the aliens' removal. An object of
/// any other class is dropped.
const SHOWN_CLASSES: [&str; 86] = [
    "Cost_Bonus",
    "Cost_Flat",
    "Cost_FlatOnEarth",
    "Modifier_AlienAssetDefense",
    "Modifier_AttackerAdjacentControlPoints",
    "Modifier_AttackerAllyControlPoints",
    "Modifier_AttackerLocalControlPoints",
    "Modifier_AttackerMissionControlShortage",
    "Modifier_AttackerPopulationIdeology",
    "Modifier_AttackingForceSize",
    "Modifier_Bureaucracy",
    "Modifier_Censorship",
    "Modifier_CouncilorAttackStat",
    "Modifier_CouncilorDefendStat",
    "Modifier_DecommissioningHab",
    "Modifier_DefendedAsset",
    "Modifier_DefenderHabSize",
    "Modifier_DefenderLocalControlPoints",
    "Modifier_DefenderMissionControlShortage",
    "Modifier_DefenderPopulationIdeology",
    "Modifier_DefendingForceSize",
    "Modifier_DetainedCouncilor",
    "Modifier_DisabledControlPoint",
    "Modifier_ExtractionDefenseSecurityApparatus",
    "Modifier_ExtractionDefense_Councilor",
    "Modifier_ExtractionDefense_JointCouncilStat",
    "Modifier_FlatModifier",
    "Modifier_HabStability",
    "Modifier_HappyElites",
    "Modifier_IdentityBlocs",
    "Modifier_IdeologicalDistance",
    "Modifier_InsufficientCPMaintenance_Defender",
    "Modifier_IntelonDefendingCouncilor",
    "Modifier_JointControlPointStat",
    "Modifier_JointCouncilStat",
    "Modifier_Legislature_ExecCP",
    "Modifier_Legislature_ExecCP_Defense",
    "Modifier_MassMedia",
    "Modifier_MyFactionLoyaltyMonitor",
    "Modifier_NationCohesion",
    "Modifier_NationDemocracy",
    "Modifier_NationPopulation",
    "Modifier_NationUnrest",
    "Modifier_NationalIndustries",
    "Modifier_NationalIndustries_Def",
    "Modifier_NationalRivalries",
    "Modifier_Oligarchs",
    "Modifier_Oligarchs_Defense",
    "Modifier_OrgDefense",
    "Modifier_OrgDefenses",
    "Modifier_OrgDefenses_Admin",
    "Modifier_OrgPoolDefense",
    "Modifier_OwnedControlPoint",
    "Modifier_ProtectionBonus",
    "Modifier_RegionalAuthorities",
    "Modifier_RegionalDefenses",
    "Modifier_ResourceSpent",
    "Modifier_SecurityApparatus",
    "Modifier_SpaceAssetPopulation",
    "Modifier_SpaceSupportShortage",
    "Modifier_TargetBroke",
    "Modifier_TargetNationGDP",
    "Modifier_TargetNegativeInfluence",
    "Modifier_TheParty_NonExecCP",
    "Modifier_TheParty_NonExecCP_Defense",
    "Modifier_UnhappyElites",
    "Modifier_Warlords",
    "Modifier_numDefendedControlPoints",
    "Resolution_Automatic",
    "Resolution_Contested",
    "Target_AlienActivity",
    "Target_AlienAsset",
    "Target_Councilor",
    "Target_EnemyHabModule",
    "Target_EnemyProjectLocation",
    "Target_Nation",
    "Target_NationFleetHab",
    "Target_NationHab",
    "Target_Org",
    "Target_OwnedControlPoint",
    "Target_Region",
    "Target_RegionBase",
    "Target_RegionCouncilorHab",
    "Target_RegionFleetHab",
    "Target_ShipHab",
    "Target_SpaceFacility",
];

/// Resources the game shows only once the player has met them. The snapshot lists
/// the player's stock of one exactly when the game shows it.
const GATED_RESOURCES: [&str; 2] = ["Antimatter", "Exotics"];

/// `dataName`s of the missions that human councilors ordinarily use. A list, so
/// that a mission added by a game update stays hidden until someone decides.
/// The alien and victory missions are left out because their names and rules give
/// away the plot. In the game's file, none of these requires an alien councilor
/// (conditions `Alien` and `AlienOrProxy`) or names a `knowledgeProject`.
const ORDINARY_MISSIONS: [&str; 32] = [
    "Advise",
    "Assassinate",
    "AssaultAlienAsset",
    "Contact",
    "ControlSpaceAsset",
    "Coup",
    "Crackdown",
    "DefendInterests",
    "Deorbit",
    "Detain",
    "DetectCouncilActivity",
    "Extract",
    "GainInfluence",
    "GoToGround",
    "HostileTakeover",
    "Inspire",
    "InvestigateAlienActivity",
    "InvestigateCouncilor",
    "Orbit",
    "Propaganda",
    "Protect",
    "Purge",
    "SabotageFacilities",
    "SabotageHabModule",
    "SabotageProject",
    "SeizeSpaceAsset",
    "SetNationalPolicy",
    "Stabilize",
    "StealProject",
    "Transfer",
    "Turn",
    "Unrest",
];

pub(crate) type Record = Map<String, Value>;

/// The game's rules files.
pub struct Templates {
    /// `<game>/TerraInvicta_Data/StreamingAssets/Templates`
    pub dir: PathBuf,
}

impl Templates {
    /// The record of type `t` whose on-screen name, `dataName` or `friendlyName` is
    /// `name`, in any case. A project also gets a `status`, `why_locked` if that is
    /// neither available nor completed, and `completed_before` if it is available again.
    ///
    /// The files are read every time, so that a game update is never missed.
    ///
    /// # Errors
    ///
    /// Returns a text for the advisor if no record that the player may see has the name,
    /// if more than one has it, or if a file of the game cannot be read. A project, hab
    /// module or trait also needs `s`: the campaign decides which ones the game shows.
    pub fn lookup(
        &self,
        t: TemplateType,
        name: &str,
        s: Option<&Snapshot>,
    ) -> Result<Value, String> {
        if s.is_none() && matches!(t, Project | HabModule | Trait) {
            return Err(format!(
                "A {} can be looked up only while a campaign is loaded, because the \
                 campaign decides which ones the game shows. Load a campaign and try again.",
                t.noun()
            ));
        }
        let mut records = self.read_all()?;
        if t == Trait {
            records.extend(self.read_traits()?.into_iter().map(|record| (t, record)));
        }
        let view = View::new(&records, s);
        let mut answer = view.lookup(t, name)?;
        if t == Mission
            && let [mission] = view.find(t, name)[..]
            && mission_texts::shows(
                mission,
                ORDINARY_MISSIONS.contains(&text(mission, "dataName")),
                s,
            )
        {
            mission_texts::add(&self.dir, mission, &mut answer);
        }
        effects::add_texts(
            &self.dir,
            &mut answer,
            s.map(|s| s.player_faction.name.as_str()),
        );
        Ok(answer)
    }

    fn read_traits(&self) -> Result<Vec<Record>, String> {
        let descriptions = self.on_screen_texts("TITraitTemplate", "TITraitTemplate.description.");
        // The game keeps the texts of the summary in two files.
        let mut rules = self.on_screen_texts("UICouncilor", "UI.Traits.");
        rules.extend(self.on_screen_texts("TITraitTemplate", "UI.Traits."));
        let mut records = self.read(Trait)?;
        for record in &mut records {
            let description = descriptions.get(text(record, "dataName")).cloned();
            traits::explain(record, &description.unwrap_or_default(), &rules);
        }
        Ok(records)
    }

    /// Every file but the traits, because any of them can hold a name to redact.
    pub(crate) fn read_all(&self) -> Result<Vec<(TemplateType, Record)>, String> {
        let mut all = Vec::new();
        for t in TemplateType::LINKED {
            all.extend(self.read(t)?.into_iter().map(|record| (t, record)));
        }
        Ok(all)
    }

    /// The records in one file, each with a `dataName` and a `display_name`. Errors
    /// never quote the file, which could reveal a secret name.
    fn read(&self, t: TemplateType) -> Result<Vec<Record>, String> {
        let path = self.dir.join(t.file_name());
        let error = |reason: String| unusable(&path, &reason);

        let bytes = fs::read(&path).map_err(|e| error(e.to_string()))?;
        let json = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        // Into `Value`, because its syntax errors give only a position. Those for
        // a wrong type quote the value.
        let json: Value = serde_json::from_slice(json)
            .map_err(|e| error(format!("it is not valid JSON ({e})")))?;
        let Value::Array(items) = json else {
            return Err(error("it is not a list of records".to_string()));
        };

        let prefix = format!("{}.displayName.", t.game_name());
        let on_screen = self.on_screen_texts(t.game_name(), &prefix);
        let mut records = Vec::new();
        for item in items {
            let Value::Object(mut record) = item else {
                return Err(error("an entry in it is not a record".to_string()));
            };
            let data_name = text(&record, "dataName");
            if data_name.is_empty() {
                return Err(error("a record in it has no dataName".to_string()));
            }
            let display_name = [text(&record, "friendlyName"), data_name]
                .into_iter()
                .find(|name| !name.is_empty())
                .unwrap_or_default();
            let display_name = on_screen
                .get(data_name)
                .map_or(display_name, String::as_str)
                .to_string();
            record.insert("display_name".to_string(), display_name.into());
            records.push(record);
        }
        Ok(records)
    }

    /// The texts whose keys start with `prefix`, by the rest of the key, from the game's English text. Other languages
    /// are not supported. Empty if the file is missing: `friendlyName` then stands in.
    ///
    /// A line is `TITechTemplate.displayName.OpenSky=Clear Skies`. Names for one
    /// starting scenario have a suffix (`OpenSky.Modern`) and so match no record.
    fn on_screen_texts(&self, file: &str, prefix: &str) -> HashMap<String, String> {
        let folder = self.dir.join("../Localization/en");
        let bytes = fs::read(folder.join(format!("{file}.en"))).unwrap_or_default();
        String::from_utf8_lossy(&bytes)
            .lines()
            .filter_map(|line| line.strip_prefix(prefix)?.split_once('='))
            .map(|(data_name, name)| (data_name.to_string(), name.trim().to_string()))
            .filter(|(_, name)| !name.is_empty())
            .collect()
    }
}

/// The error for a game file that cannot be read. `reason` must not quote the
/// file, which could reveal a secret name.
pub(crate) fn unusable(path: &Path, reason: &str) -> String {
    format!(
        "{} cannot be used: {reason}. Check that the server is set to the \
         folder where Terra Invicta is installed. If it is, verify the game's \
         files in Steam.",
        path.display()
    )
}

/// A field's text, or `""` if it is missing or is not text.
pub(crate) fn text<'a>(record: &'a Record, field: &str) -> &'a str {
    record.get(field).and_then(Value::as_str).unwrap_or("")
}

/// The records as the game shows them to the player at one moment.
pub(crate) struct View<'a> {
    records: &'a [(TemplateType, Record)],
    snapshot: Option<&'a Snapshot>,
    /// `dataName`s of the shown projects, all of them in the project file.
    projects: HashSet<&'a str>,
    /// Lower-case on-screen names of the missions that councilors have.
    councilor_missions: HashSet<String>,
    /// Lower-case on-screen names of the traits that a screen shows for a councilor.
    councilor_traits: HashSet<String>,
    /// Lower-case names of hidden records, with what replaces each.
    hidden_names: HashMap<String, String>,
    /// Lower-case names of the gated resources that the game does not show.
    hidden_resources: Vec<String>,
}

impl<'a> View<'a> {
    pub(crate) fn new(
        records: &'a [(TemplateType, Record)],
        snapshot: Option<&'a Snapshot>,
    ) -> Self {
        let mut listed = HashSet::new();
        let mut councilor_missions = HashSet::new();
        let mut councilor_traits = HashSet::new();
        let mut resources = None;
        if let Some(s) = snapshot {
            let research = &s.research;
            listed.extend(research.visible_projects.iter().map(String::as_str));
            listed.extend(research.available_projects.iter().map(String::as_str));
            listed.extend(research.completed_projects.iter().map(String::as_str));
            for councilor in &s.councilors {
                let offers = councilor.augmentations.iter().flatten();
                let offered = offers.flat_map(|o| o.gains.iter().chain(&o.loses));
                let traits = councilor.traits.iter().flatten().chain(offered);
                councilor_traits.extend(traits.map(|name| name.to_lowercase()));
                let missions = councilor.missions.iter().flatten();
                let missions = missions.chain(&councilor.current_mission);
                councilor_missions.extend(missions.map(|mission| mission.to_lowercase()));
            }
            let player = player(s);
            resources = player.and_then(|player| player.resources.as_ref());
        }
        let mut view = Self {
            records,
            snapshot,
            projects: records
                .iter()
                .filter(|(t, _)| *t == Project)
                .map(|(_, record)| text(record, "dataName"))
                .filter(|name| listed.contains(name))
                .collect(),
            councilor_missions,
            councilor_traits,
            hidden_names: HashMap::new(),
            hidden_resources: GATED_RESOURCES
                .iter()
                .filter(|name| resources.is_none_or(|resources| !resources.contains_key(**name)))
                .map(|name| name.to_lowercase())
                .collect(),
        };
        view.hidden_names = view.find_hidden_names();
        view
    }

    fn find_hidden_names(&self) -> HashMap<String, String> {
        let mut names = HashMap::new();
        // Some records share a name. A shown record's name is no secret, but a
        // reference is usually a `dataName`, so a hidden record's `dataName` counts
        // as hidden even if it is also what a shown one is called.
        for fields in [&["friendlyName", "display_name"][..], &["dataName"]] {
            for shown in [false, true] {
                for (t, record) in self.records.iter().filter(|(t, _)| *t != Trait) {
                    if self.shows(*t, record) != shown {
                        continue;
                    }
                    for field in fields {
                        let name = text(record, field).to_lowercase();
                        if shown {
                            names.remove(&name);
                        } else {
                            names.insert(name, format!("hidden {}", t.noun()));
                        }
                    }
                }
            }
        }
        // A record without a `friendlyName`.
        names.remove("");
        names
    }

    pub(crate) fn shows(&self, t: TemplateType, record: &Record) -> bool {
        match t {
            Tech => true,
            Project => self.projects.contains(text(record, "dataName")),
            HabModule => match record.get("requiredProjectName") {
                None | Some(Value::Null) => {
                    self.snapshot.is_some() && record.get("alienModule") != Some(&Value::Bool(true))
                }
                Some(project) => project
                    .as_str()
                    .is_some_and(|project| self.projects.contains(project)),
            },
            Mission => {
                ORDINARY_MISSIONS.contains(&text(record, "dataName"))
                    || self
                        .councilor_missions
                        .contains(&text(record, "display_name").to_lowercase())
            }
            Trait => self
                .councilor_traits
                .contains(&text(record, "display_name").to_lowercase()),
        }
    }

    /// The shown records of type `t` called `name`.
    pub(crate) fn find(&self, t: TemplateType, name: &str) -> Vec<&'a Record> {
        let wanted = name.trim().to_lowercase();
        // Hidden records are left out before any name is compared, so they cannot
        // affect the answer.
        let matching = |fields: &[&str]| -> Vec<&'a Record> {
            self.records
                .iter()
                .filter(|(record_type, record)| *record_type == t && self.shows(t, record))
                .map(|(_, record)| record)
                .filter(|record| {
                    let is_wanted = |field: &&str| text(record, field).to_lowercase() == wanted;
                    !wanted.is_empty() && fields.iter().any(is_wanted)
                })
                .collect()
        };
        // `dataName` first, or a record whose `dataName` is another's name could
        // never be asked for.
        let mut found = matching(&["dataName"]);
        if found.is_empty() {
            found = matching(&["display_name", "friendlyName"]);
        }
        found
    }

    pub(crate) fn lookup(&self, t: TemplateType, name: &str) -> Result<Value, String> {
        let found = self.find(t, name);
        match found[..] {
            [] if t == Tech => Err(format!(
                "There is no tech named \"{name}\". Check the spelling."
            )),
            [] if t == Trait => Err(format!(
                "No councilor that you can see has or can get a trait named \"{name}\". Check \
                 the spelling."
            )),
            [] => Err(format!(
                "The game shows no {} named \"{name}\". Check the spelling. If it is \
                 right, the game may not show it yet.",
                t.noun()
            )),
            [record] => Ok(self.answer(t, record)),
            _ => {
                let names: Vec<&str> = found.iter().map(|r| text(r, "dataName")).collect();
                Err(format!(
                    "\"{name}\" matches more than one {}: {}. Ask for one of these.",
                    t.noun(),
                    names.join(", ")
                ))
            }
        }
    }

    /// What is shown of a shown record.
    fn answer(&self, t: TemplateType, record: &Record) -> Value {
        let mut answer = Record::new();
        for (field, value) in record {
            let field_name = field.as_str();
            let shown = match field_name {
                "dataName" | "friendlyName" | "display_name" => Some(value.clone()),
                _ if !t.fields().contains(&field_name) || self.hides_resource(field) => None,
                // Tags such as `SolarMirror`, which is also a module's `dataName`.
                "specialRules" => Some(value.clone()),
                _ => self.redact(value),
            };
            if let Some(shown) = shown {
                answer.insert(field.clone(), shown);
            }
        }
        // No screen says what these do before the mission, but the primer has the rules.
        if t == Mission && matches!(text(record, "dataName"), "Advise" | "Propaganda") {
            let name = match text(record, "dataName") {
                "Propaganda" => "Public Campaign",
                name => name,
            };
            answer.insert(
                "effect".to_string(),
                format!(
                    "How much it does: see \"{name}\" in the primer that `lookup_rules` returns \
                     without a query."
                )
                .into(),
            );
        }
        if t == Project {
            let data_name = text(record, "dataName");
            let mut status = self.project_status(record);
            if status == "locked"
                && let Some(s) = self.snapshot
            {
                let (exact, why) = research::why_locked(self.records, self, s, record);
                status = exact;
                answer.insert("why_locked".to_string(), why.into());
            }
            answer.insert("status".to_string(), status.into());
            let research = self.snapshot.map(|s| &s.research);
            if status == "available"
                && research.is_some_and(|r| r.completed_projects.iter().any(|p| p == data_name))
            {
                answer.insert("completed_before".to_string(), true.into());
            }
        }
        answer.into()
    }

    fn project_status(&self, record: &Record) -> &'static str {
        let data_name = text(record, "dataName");
        let listed = |list: &[String]| list.iter().any(|name| name == data_name);
        let repeats = record.get("repeatable") == Some(&Value::Bool(true));
        match self.snapshot.map(|s| &s.research) {
            // One that can be repeated is in both lists while it can be started again.
            Some(research)
                if listed(&research.completed_projects)
                    && !(repeats && listed(&research.available_projects)) =>
            {
                "completed"
            }
            Some(research) if listed(&research.available_projects) => "available",
            _ => "locked",
        }
    }

    /// `value` with hidden references replaced, or `None` if it must be left out.
    fn redact(&self, value: &Value) -> Option<Value> {
        match value {
            Value::Array(items) => {
                let mut answer = Vec::new();
                for item in items {
                    let Some(redacted) = self.redact(item) else {
                        continue;
                    };
                    // Repeats would say how many hidden things there are.
                    if self.hidden_reference(item).is_none() || !answer.contains(&redacted) {
                        answer.push(redacted);
                    }
                }
                Some(answer.into())
            }
            Value::Object(fields) => {
                if let Some(class) = fields.get("$type")
                    && !class.as_str().is_some_and(is_shown_class)
                {
                    return None;
                }
                let resource = ["resource", "resourceType"].map(|field| text(fields, field));
                if resource.iter().any(|name| self.hides_resource(name)) {
                    return None;
                }
                // The other fields describe the hidden thing, so they go too.
                if let Some(marker) = self.hidden_reference(value) {
                    return Some(marker.into());
                }
                let shown = fields.iter().filter(|(field, _)| {
                    NESTED_FIELDS.contains(&field.as_str()) && !self.hides_resource(field)
                });
                let shown = shown.filter_map(|(field, value)| {
                    let shown = if is_gated_resource(field, value) {
                        value.clone()
                    } else {
                        self.redact(value)?
                    };
                    Some((field.clone(), shown))
                });
                Some(Value::Object(shown.collect()))
            }
            _ => match self.hidden_reference(value) {
                Some(marker) => Some(marker.into()),
                None => Some(value.clone()),
            },
        }
    }

    /// What replaces the first hidden record named in `value`, at any depth.
    fn hidden_reference(&self, value: &Value) -> Option<&str> {
        match value {
            Value::String(text) => self
                .hidden_names
                .get(&text.to_lowercase())
                .map(String::as_str),
            Value::Array(items) => items.iter().find_map(|item| self.hidden_reference(item)),
            Value::Object(fields) => fields
                .iter()
                .filter(|(field, value)| !is_gated_resource(field, value))
                .find_map(|(_, value)| self.hidden_reference(value)),
            _ => None,
        }
    }

    /// Whether `name` is a gated resource that the game does not show, or the field
    /// for a module's income of one.
    fn hides_resource(&self, name: &str) -> bool {
        let resource = name
            .strip_prefix("income")
            .and_then(|name| name.strip_suffix("_month"))
            .unwrap_or(name);
        self.hidden_resources.contains(&resource.to_lowercase())
    }
}

/// Whether `value` names a resource here and not the project that shares its name:
/// `Exotics` is both.
fn is_gated_resource(field: &str, value: &Value) -> bool {
    matches!(field, "resource" | "resourceType")
        && value
            .as_str()
            .is_some_and(|name| GATED_RESOURCES.contains(&name))
}

fn is_shown_class(class: &str) -> bool {
    class
        .strip_prefix("TIMission")
        .is_some_and(|class| SHOWN_CLASSES.contains(&class))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const SNAPSHOT: &str = include_str!("../../contract/samples/snapshot.json");

    fn fixtures() -> Templates {
        Templates {
            dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Templates"),
        }
    }

    /// A copy of the fixtures in which `change` has been applied to one file.
    fn changed(t: TemplateType, change: impl FnOnce(&mut Value)) -> (tempfile::TempDir, Templates) {
        let game = tempfile::tempdir().unwrap();
        for folder in ["Templates", "Localization/en"] {
            let to = game.path().join(folder);
            fs::create_dir_all(&to).unwrap();
            for entry in fs::read_dir(fixtures().dir.join("..").join(folder)).unwrap() {
                let entry = entry.unwrap();
                fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
            }
        }
        let templates = Templates {
            dir: game.path().join("Templates"),
        };
        let path = templates.dir.join(t.file_name());
        let mut records = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        change(&mut records);
        fs::write(&path, records.to_string()).unwrap();
        (game, templates)
    }

    /// `s` with the player's stock of `resource` shown.
    fn showing_resource(mut s: Snapshot, resource: &str) -> Snapshot {
        let player = s.player_faction.id;
        let faction = s.factions.iter_mut().find(|f| f.id == player).unwrap();
        let resources = faction.resources.as_mut().unwrap();
        resources.insert(resource.to_string(), 0.0);
        s
    }

    /// The sample snapshot with these project lists, and councilors who have no
    /// missions.
    fn snapshot(visible: &[&str], available: &[&str], completed: &[&str]) -> Snapshot {
        with_councilor(visible, available, completed, json!([]), Value::Null)
    }

    fn with_councilor(
        visible: &[&str],
        available: &[&str],
        completed: &[&str],
        missions: Value,
        current_mission: Value,
    ) -> Snapshot {
        let mut sample: Value = serde_json::from_str(SNAPSHOT).unwrap();
        sample["research"]["visible_projects"] = json!(visible);
        sample["research"]["available_projects"] = json!(available);
        sample["research"]["completed_projects"] = json!(completed);
        for councilor in sample["councilors"].as_array_mut().unwrap() {
            councilor["missions"] = Value::Null;
            councilor["current_mission"] = Value::Null;
        }
        sample["councilors"][0]["missions"] = missions;
        sample["councilors"][0]["current_mission"] = current_mission;
        serde_json::from_value(sample).unwrap()
    }

    /// Lantern is completed and Kite is locked but visible. Everything that needs
    /// `Project_HushedBeacon` is hidden.
    fn mid_game() -> Snapshot {
        snapshot(
            &["Project_Lantern", "Project_Kite"],
            &[],
            &["Project_Lantern"],
        )
    }

    /// Fails unless `name` gets the answer that a made-up name gets.
    fn assert_same_as_nonexistent(
        templates: &Templates,
        t: TemplateType,
        name: &str,
        s: Option<&Snapshot>,
    ) {
        const MADE_UP: &str = "No Such Thing";
        let normalized = |query: &str| {
            templates
                .lookup(t, query, s)
                .map_err(|message| message.replace(query, "<query>"))
        };
        let hidden = normalized(name);
        assert!(hidden.is_err(), "{name} is revealed: {hidden:?}");
        assert_eq!(
            hidden,
            normalized(MADE_UP),
            "the answer for {name} differs from the one for a name that does not exist"
        );
    }

    #[test]
    fn tech_found_by_friendly_name() {
        let tech = fixtures().lookup(Tech, "open sky", None).unwrap();

        assert_eq!(tech["dataName"], "OpenSky");
        assert_eq!(tech["researchCost"], 100);
    }

    #[test]
    fn data_name_matches_in_any_case() {
        let s = mid_game();

        let project = fixtures()
            .lookup(Project, " project_LANTERN ", Some(&s))
            .unwrap();

        assert_eq!(project["dataName"], "Project_Lantern");
    }

    #[test]
    fn available_project_shown() {
        let s = snapshot(&["Project_Kite"], &["Project_Kite"], &[]);

        let project = fixtures().lookup(Project, "Kite", Some(&s)).unwrap();

        assert_eq!(project["status"], "available");
        assert_eq!(project["researchCost"], 20);
    }

    #[test]
    fn completed_project_shown() {
        let project = fixtures().lookup(Project, "Lantern", Some(&mid_game()));

        assert_eq!(project.unwrap()["status"], "completed");
    }

    /// Both lists have both projects, and Kite can be repeated.
    #[test]
    fn project_need_not_be_in_visible_projects() {
        let s = snapshot(
            &[],
            &["Project_Kite", "Project_Lantern"],
            &["Project_Kite", "Project_Lantern"],
        );

        let lookup = |name| fixtures().lookup(Project, name, Some(&s)).unwrap();

        assert_eq!(lookup("Kite")["status"], "available");
        assert_eq!(lookup("Kite")["completed_before"], true);
        assert_eq!(lookup("Lantern")["status"], "completed");
        assert_eq!(lookup("Lantern").get("completed_before"), None);
    }

    #[test]
    fn visible_locked_project_shown_with_status_locked() {
        let project = fixtures().lookup(Project, "Kite", Some(&mid_game()));

        assert_eq!(project.unwrap()["status"], "locked");
    }

    #[test]
    fn a_locked_project_says_what_research_path_says() {
        let lookup = |s: &Snapshot| fixtures().lookup(Project, "Kite", Some(s)).unwrap();
        // OpenSky and Lantern are done, and what is left is hidden.
        let mut s = mid_game();
        s.research.finished_techs = vec!["OpenSky".to_string()];
        let project = lookup(&s);
        assert_eq!(project["status"], "locked");
        let why = project["why_locked"].as_str().unwrap();
        assert!(why.contains("does not show yet is also needed"), "{why}");
        assert!(why.contains("`research_path`"), "{why}");
        assert!(!why.contains("Beacon"), "names a hidden project: {why}");

        // Everything before it is done.
        let mut s = snapshot(
            &["Project_Kite", "Project_HushedBeacon"],
            &[],
            &["Project_Lantern", "Project_HushedBeacon"],
        );
        s.research.finished_techs = vec!["OpenSky".to_string()];
        let project = lookup(&s);
        assert_eq!(project["status"], "waiting_to_unlock");
        let why = project["why_locked"].as_str().unwrap();
        assert!(why.contains("is done, but it is not unlocked"), "{why}");
    }

    #[test]
    fn a_project_that_is_not_locked_gives_no_reason() {
        for s in [
            snapshot(&[], &["Project_Kite"], &[]),
            snapshot(&[], &[], &["Project_Kite"]),
        ] {
            let project = fixtures().lookup(Project, "Kite", Some(&s)).unwrap();
            assert_eq!(project.get("why_locked"), None);
        }
    }

    #[test]
    fn hidden_project_says_only_not_shown_yet() {
        let s = mid_game();
        for name in ["Project_HushedBeacon", "the quiet light", "Silent Signal"] {
            assert_same_as_nonexistent(&fixtures(), Project, name, Some(&s));
        }

        // Asked for in lower case, so a stored spelling can only come from the file.
        let answer = fixtures()
            .lookup(Project, "project_hushedbeacon", Some(&s))
            .unwrap_err();
        assert!(answer.contains("may not show it yet"), "{answer}");
        for secret in ["Hushed", "Quiet", "Silent", "31337", "Effect"] {
            assert!(!answer.contains(secret), "{secret} is in: {answer}");
        }
    }

    #[test]
    fn module_without_project_shown() {
        let module = fixtures().lookup(HabModule, "Shed", Some(&mid_game()));

        assert_eq!(module.unwrap()["crew"], 1);
    }

    #[test]
    fn alien_module_without_project_hidden() {
        let (_dir, templates) = changed(HabModule, |modules| {
            modules[0]["alienModule"] = json!(true);
        });

        assert_same_as_nonexistent(&templates, HabModule, "Shed", Some(&mid_game()));
    }

    #[test]
    fn module_with_visible_locked_project_shown() {
        let module = fixtures().lookup(HabModule, "Kite Bay", Some(&mid_game()));

        assert_eq!(module.unwrap()["requiredProjectName"], "Project_Kite");
    }

    #[test]
    fn module_with_hidden_project_hidden() {
        for name in ["WhisperTower", "Tower of Whispers", "Murmur Mast"] {
            assert_same_as_nonexistent(&fixtures(), HabModule, name, Some(&mid_game()));
        }
    }

    #[test]
    fn module_whose_project_is_not_in_the_project_file_hidden() {
        let (_dir, templates) = changed(HabModule, |modules| {
            modules[0]["requiredProjectName"] = json!("Project_Removed");
        });
        let s = snapshot(&["Project_Removed"], &[], &[]);

        assert_same_as_nonexistent(&templates, HabModule, "Shed", Some(&s));
    }

    #[test]
    fn mission_that_is_not_ordinary_is_hidden() {
        for s in [None, Some(&mid_game())] {
            for name in ["Sleepwalks", "Night Visits", "Dream Visits", "LanternWin"] {
                assert_same_as_nonexistent(&fixtures(), Mission, name, s);
            }
        }
    }

    /// The snapshot holds on-screen names.
    #[test]
    fn mission_a_councilor_has_is_shown() {
        for (missions, current) in [
            (json!(["Dream Visits"]), Value::Null),
            (Value::Null, json!("dream visits")),
        ] {
            let s = with_councilor(&[], &[], &[], missions, current);

            let mission = fixtures().lookup(Mission, "Sleepwalks", Some(&s)).unwrap();

            assert_eq!(mission["display_name"], "Dream Visits");
            assert_same_as_nonexistent(&fixtures(), Mission, "LanternWin", Some(&s));
        }
    }

    /// The codex does not list Sleepwalks, so only a councilor's own mission list shows
    /// what it does.
    #[test]
    fn a_mission_seen_only_on_a_foreign_councilor_has_no_description() {
        for mine in [true, false] {
            let mut s = with_councilor(&[], &[], &[], json!(["Dream Visits"]), Value::Null);
            for councilor in &mut s.councilors {
                councilor.is_mine = mine;
            }
            let mission = fixtures().lookup(Mission, "Sleepwalks", Some(&s)).unwrap();
            let expected = mine.then_some("Walk in their dreams.");
            assert_eq!(mission.get("description").and_then(Value::as_str), expected);
            assert_eq!(mission.get("description_note"), None);
        }
    }

    #[test]
    fn a_mission_without_its_text_file_says_so() {
        let (dir, templates) = changed(Mission, |_| {});
        let file = dir.path().join("Localization/en/TIMissionTemplate.en");
        fs::remove_file(file).unwrap();
        let mission = templates.lookup(Mission, "Advise", None).unwrap();
        assert_eq!(mission.get("description"), None);
        assert!(mission["description_note"].is_string());
    }

    #[test]
    fn hidden_project_reference_is_redacted() {
        let (_dir, templates) = changed(Project, |projects| {
            projects[1]["altPrereq0"] = json!("silent signal");
        });
        let s = mid_game();

        let project = templates.lookup(Project, "Kite", Some(&s)).unwrap();
        let module = templates.lookup(HabModule, "Shed", Some(&s)).unwrap();

        assert_eq!(
            project["prereqs"],
            json!(["OpenSky", "Project_Lantern", "hidden project"])
        );
        assert_eq!(project["altPrereq0"], "hidden project");
        assert_eq!(module["unlocksProjectName"], "hidden project");
    }

    /// What is beside a hidden name describes the hidden thing.
    #[test]
    fn object_holding_a_hidden_reference_is_replaced_whole() {
        let (_dir, templates) = changed(Project, |projects| {
            projects[1]["resourcesGranted"] = json!([
                { "resource": "Money", "value": 1 },
                { "category": "Project_HushedBeacon", "value": 31337 },
                { "bonus": { "category": "The Quiet Light" }, "value": 31338 },
                { "unlisted": ["Silent Signal"], "value": 31339 },
                { "resource": "Project_HushedBeacon", "value": 31340 },
                { "resource": "Boost", "value": 2 },
            ]);
        });

        let project = templates.lookup(Project, "Kite", Some(&mid_game()));

        assert_eq!(
            project.unwrap()["resourcesGranted"],
            json!([
                { "resource": "Money", "value": 1 },
                "hidden project",
                { "resource": "Boost", "value": 2 },
            ])
        );
    }

    #[test]
    fn reference_is_shown_once_its_target_is() {
        let s = snapshot(&["Project_Kite", "Project_HushedBeacon"], &[], &[]);

        let module = fixtures().lookup(HabModule, "KiteBay", Some(&s)).unwrap();

        assert_eq!(module["upgradesFromName"], "WhisperTower");
    }

    #[test]
    fn hidden_module_reference_is_redacted() {
        let module = fixtures().lookup(HabModule, "KiteBay", Some(&mid_game()));

        assert_eq!(module.unwrap()["upgradesFromName"], "hidden module");
    }

    /// The tech tree shows the benefits of every project it shows, and some effects
    /// are named after a hidden mission.
    #[test]
    fn shown_project_keeps_its_effects() {
        let effects = |name| {
            let project = fixtures().lookup(Project, name, Some(&mid_game()));
            project.unwrap()["effects"].clone()
        };

        assert_eq!(
            effects("Lantern"),
            json!([{ "id": "Effect_WarnOfSleepwalks", "text": "Sleepwalks are seen 25% sooner" }])
        );
        assert_eq!(
            effects("Kite"),
            json!([{ "id": "Effect_StopSleepwalks", "text": "Sleepwalks end" }])
        );
    }

    /// They are tags that happen to share a module's name.
    #[test]
    fn special_rules_are_not_references() {
        let module = fixtures().lookup(HabModule, "Shed", Some(&mid_game()));

        assert_eq!(
            module.unwrap()["specialRules"],
            json!(["WhisperTower", "PowerFirst"])
        );
    }

    #[test]
    fn resource_is_shown_only_when_the_snapshot_lists_it() {
        let (_dir, templates) = changed(Project, |projects| {
            projects[1]["resourcesGranted"] = json!([
                { "resource": "Exotics", "value": 1 },
                { "resource": "Money", "value": 2 },
            ]);
            // As in the game, where a project and the resource share a name.
            projects[2]["friendlyName"] = json!("Exotics");
        });
        let hidden = mid_game();
        let shown = showing_resource(mid_game(), "Exotics");
        let module = |s| templates.lookup(HabModule, "Shed", Some(s)).unwrap();
        let granted = |s| {
            let project = templates.lookup(Project, "Kite", Some(s)).unwrap();
            project["resourcesGranted"].clone()
        };

        assert_eq!(
            module(&hidden)["weightedBuildMaterials"],
            json!({ "metals": 0.5 })
        );
        assert_eq!(module(&hidden).get("incomeExotics_month"), None);
        assert_eq!(module(&hidden)["incomeMoney_month"], 3);
        assert_eq!(
            granted(&hidden),
            json!([{ "resource": "Money", "value": 2 }])
        );

        assert_eq!(
            module(&shown)["weightedBuildMaterials"],
            json!({ "metals": 0.5, "exotics": 0.1 })
        );
        assert_eq!(module(&shown)["incomeExotics_month"], 4);
        assert_eq!(
            granted(&shown),
            json!([
                { "resource": "Exotics", "value": 1 },
                { "resource": "Money", "value": 2 },
            ])
        );
        assert_eq!(
            module(&shown)["supportMaterials_month"],
            json!({ "money": 1 }),
            "showing Exotics must not show Antimatter"
        );
    }

    #[test]
    fn number_of_hidden_references_is_not_shown() {
        let (_dir, templates) = changed(Project, |projects| {
            let mut second = projects[2].clone();
            second["dataName"] = json!("Project_Second");
            second["friendlyName"] = json!("Second Secret");
            projects.as_array_mut().unwrap().push(second);
            projects[1]["prereqs"] = json!([
                "Project_HushedBeacon",
                "OpenSky",
                "Project_Second",
                "OpenSky"
            ]);
        });

        let project = templates.lookup(Project, "Kite", Some(&mid_game()));

        assert_eq!(
            project.unwrap()["prereqs"],
            json!(["hidden project", "OpenSky", "OpenSky"])
        );
    }

    /// The name of a shown record is not a secret, even if a hidden one shares it.
    #[test]
    fn shown_names_are_not_redacted() {
        let (_dir, templates) = changed(Project, |projects| {
            projects[2]["friendlyName"] = json!("Open Sky");
            projects[2]["dataName"] = json!("Project_OpenSky");
            projects[1]["prereqs"] = json!(["OpenSky", "Open Sky", "Project_OpenSky"]);
        });

        let project = templates.lookup(Project, "Kite", Some(&mid_game()));

        assert_eq!(
            project.unwrap()["prereqs"],
            json!(["OpenSky", "Open Sky", "hidden project"])
        );
    }

    #[test]
    fn unlisted_fields_are_omitted() {
        let (_dir, templates) = changed(Tech, |techs| {
            techs[0]["addedByAnUpdate"] = json!("Nest");
        });
        let s = mid_game();

        let fields = |t, name| -> Vec<String> {
            let record = templates.lookup(t, name, Some(&s)).unwrap();
            record.as_object().unwrap().keys().cloned().collect()
        };

        assert_eq!(
            fields(Tech, "OpenSky"),
            [
                "dataName",
                "display_name",
                "effects",
                "friendlyName",
                "researchCost"
            ]
        );
        // Not the objectives, milestone, org, chances or AI fields.
        assert_eq!(
            fields(Project, "Kite"),
            [
                "dataName",
                "display_name",
                "effects",
                "friendlyName",
                "prereqs",
                "repeatable",
                "researchCost",
                "status",
                "why_locked"
            ]
        );
        // Not `alienModule` or the art path.
        let shed = fields(HabModule, "Shed");
        assert!(shed.contains(&"crew".to_string()), "{shed:?}");
        for field in ["alienModule", "baseIconResource"] {
            assert!(!shed.contains(&field.to_string()), "{shed:?}");
        }
    }

    #[test]
    fn unlisted_class_names_and_nested_fields_are_omitted() {
        let mut mission = fixtures().lookup(Mission, "Advise", None).unwrap();
        // The server's own words.
        mission.as_object_mut().unwrap().remove("effect");

        assert_eq!(
            mission,
            json!({
                "dataName": "Advise",
                "friendlyName": "Give Advice",
                "display_name": "Counsel",
                "description": "Talk to a nation about research.",
                "timing": "This one is over at once.",
                "cost": {
                    "$type": "TIMissionCost_Flat",
                    "resourceType": "Influence",
                    "value": 5,
                },
                "target": { "$type": "TIMissionTarget_Nation" },
                "resolutionMethod": {
                    "$type": "TIMissionResolution_Contested",
                    "attackingModifiers": [{
                        "$type": "TIMissionModifier_CouncilorAttackStat",
                        "attackerAttribute": "Persuasion",
                    }],
                    "defendingModifiers": [{
                        "$type": "TIMissionModifier_FlatModifier",
                        "flatModifier": 2,
                    }],
                },
            })
        );
    }

    #[test]
    fn found_by_the_name_on_screen() {
        let s = mid_game();
        for (t, on_screen, data_name) in [
            (Tech, "clear skies", "OpenSky"),
            (Project, "Box Kite", "Project_Kite"),
            (HabModule, "Tool Shed", "Shed"),
            (Mission, "Counsel", "Advise"),
        ] {
            let record = fixtures().lookup(t, on_screen, Some(&s)).unwrap();

            assert_eq!(record["dataName"], data_name);
        }
    }

    #[test]
    fn friendly_name_stands_in_for_missing_text() {
        let (game, templates) = changed(Tech, |_| {});
        let display_name = || {
            let tech = templates.lookup(Tech, "DeepSky", None).unwrap();
            tech["display_name"].clone()
        };

        assert_eq!(display_name(), "Deep Sky", "its line is absent");
        fs::remove_dir_all(game.path().join("Localization")).unwrap();
        assert_eq!(display_name(), "Deep Sky", "the file is absent");
    }

    #[test]
    fn on_screen_name_of_several_shown_records_is_ambiguous() {
        let (game, templates) = changed(Project, |_| {});
        fs::write(
            game.path().join("Localization/en/TIProjectTemplate.en"),
            "TIProjectTemplate.displayName.Project_Lantern=Lamp\r\n\
             TIProjectTemplate.displayName.Project_Kite=Lamp\r\n\
             TIProjectTemplate.displayName.Project_HushedBeacon=Lamp\r\n",
        )
        .unwrap();

        let answer = templates.lookup(Project, "Lamp", Some(&mid_game()));

        let answer = answer.unwrap_err();
        assert!(
            answer.contains("Project_Lantern, Project_Kite."),
            "{answer}"
        );
    }

    #[test]
    fn no_snapshot_allows_only_tech_and_mission() {
        let templates = fixtures();

        let tech = templates.lookup(Tech, "DeepSky", None).unwrap();
        let mission = templates.lookup(Mission, "Give Advice", None).unwrap();

        assert_eq!(tech["researchCost"], 200);
        assert_eq!(mission["dataName"], "Advise");
        for (t, name) in [
            (Project, "Project_Lantern"),
            (Project, "No Such Thing"),
            (HabModule, "Shed"),
            (HabModule, "No Such Thing"),
        ] {
            let answer = templates.lookup(t, name, None).unwrap_err();
            assert!(answer.contains("Load a campaign"), "{answer}");
            assert!(!answer.contains(name), "{answer}");
        }
    }

    #[test]
    fn no_snapshot_redacts_every_project() {
        let (_dir, templates) = changed(Tech, |techs| {
            techs[0]["prereqs"] = json!(["Project_Lantern", "Project_Kite"]);
        });

        let tech = templates.lookup(Tech, "OpenSky", None).unwrap();

        assert_eq!(tech["prereqs"], json!(["hidden project"]));
    }

    #[test]
    fn ambiguous_name_does_not_list_hidden_records() {
        let (_dir, templates) = changed(Project, |projects| {
            for project in projects.as_array_mut().unwrap() {
                project["friendlyName"] = json!("Lamp");
            }
        });
        let both = mid_game();
        let one = snapshot(&["Project_Kite"], &[], &[]);
        let none = snapshot(&[], &[], &[]);

        let answer = templates.lookup(Project, "lamp", Some(&both)).unwrap_err();
        assert!(answer.contains("Project_Lantern, Project_Kite"), "{answer}");
        assert!(!answer.contains("Hushed"), "{answer}");

        let only = templates.lookup(Project, "lamp", Some(&one)).unwrap();
        assert_eq!(only["dataName"], "Project_Kite");
        assert_same_as_nonexistent(&templates, Project, "Lamp", Some(&none));
    }

    /// Otherwise a record whose `dataName` is another's `friendlyName` could never
    /// be asked for.
    #[test]
    fn data_name_wins_over_friendly_name() {
        let (_dir, templates) = changed(Tech, |techs| {
            techs[1]["friendlyName"] = json!("OpenSky");
        });

        let tech = templates.lookup(Tech, "OpenSky", None).unwrap();

        assert_eq!(tech["researchCost"], 100);
    }

    #[test]
    fn byte_order_mark_is_accepted() {
        let (_dir, templates) = changed(Tech, |_| {});
        let path = templates.dir.join("TITechTemplate.json");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("\u{feff}{text}")).unwrap();

        assert!(templates.lookup(Tech, "OpenSky", None).is_ok());
    }

    #[test]
    fn changed_file_is_read_again() {
        let (_dir, templates) = changed(Tech, |_| {});
        assert!(templates.lookup(Tech, "OpenSky", None).is_ok());

        fs::write(
            templates.dir.join("TITechTemplate.json"),
            r#"[{"dataName": "NewTech"}]"#,
        )
        .unwrap();

        assert!(templates.lookup(Tech, "OpenSky", None).is_err());
        assert!(templates.lookup(Tech, "NewTech", None).is_ok());
    }

    /// The project file is needed even for a tech, to know what to redact.
    #[test]
    fn missing_or_bad_file_is_named_without_quoting_it() {
        let bad = [
            None,
            Some(r#"[{"dataName": "Project_HushedBeacon""#),
            Some(r#"{"dataName": "Project_HushedBeacon"}"#),
            Some(r#"["Project_HushedBeacon"]"#),
            Some(r#"[{"friendlyName": "Project_HushedBeacon"}]"#),
        ];
        for contents in bad {
            let (_dir, templates) = changed(Project, |_| {});
            let path = templates.dir.join("TIProjectTemplate.json");
            match contents {
                None => fs::remove_file(&path).unwrap(),
                Some(text) => fs::write(&path, text).unwrap(),
            }

            let answer = templates.lookup(Tech, "OpenSky", None).unwrap_err();

            assert!(answer.contains(path.to_str().unwrap()), "{answer}");
            assert!(answer.contains("Check that"), "{answer}");
            assert!(!answer.contains("Hushed"), "{answer}");
        }
    }

    #[test]
    fn a_trait_shows_what_it_does_and_hides_what_it_comes_from() {
        let answer = fixtures().lookup(Trait, "government", Some(&mid_game()));
        assert_eq!(
            answer,
            Ok(json!({
                "dataName": "Government",
                "friendlyName": "Official",
                "display_name": "Government",
                "description": "Knows the right doors.",
                "attribute_changes": ["+1 Administration"],
                "special_rule": "Opens doors.",
                "techBonuses": [{ "category": "SocialScience", "bonus": 0.15 }],
                "incomeInfluence": 1.5,
                "missionsGrantedNames": ["Advise", "hidden mission"],
            }))
        );
    }

    #[test]
    fn a_trait_on_offer_is_shown_and_one_that_nobody_has_is_not() {
        let s = mid_game();
        assert!(fixtures().lookup(Trait, "Senator", Some(&s)).is_ok());
        for name in ["Intern", "Secret Intern"] {
            assert_same_as_nonexistent(&fixtures(), Trait, name, Some(&s));
        }
        assert!(fixtures().lookup(Trait, "Senator", None).is_err());
    }

    #[test]
    #[ignore = "needs the installed game's files: run `just check-game`"]
    fn every_real_trait_can_be_put_into_words() {
        let templates = Templates {
            dir: crate::real_game::templates(),
        };
        let traits = templates.read_traits().expect("a usable file");
        assert!(traits.len() > 100, "{}", traits.len());
        let config = fs::read_to_string(templates.dir.join("TIGlobalConfig.json")).unwrap();
        assert!(
            !config.contains("HighUnrestDefinition"),
            "see traits::HIGH_UNREST"
        );
        let ruled = traits.iter().filter(|r| r.contains_key("special_rule"));
        assert!(ruled.count() > 10);
        for record in &traits {
            let words = json!(record.get("attribute_changes")).to_string();
            assert!(!words.contains("cannot put into words"), "{words}");
            let id = text(record, "dataName");
            assert!(id == "dummy" || record.contains_key("description"), "{id}");
            for (raw, field) in [
                ("detectionInvBonus", "detection"),
                ("detectionEspBonus", "detection"),
                ("restrictedLocations", "cannot_go"),
            ] {
                assert!(
                    !record.contains_key(raw) || record.contains_key(field),
                    "{id}"
                );
            }
            for field in [
                "attribute_changes",
                "special_rule",
                "priority_bonuses",
                "detection",
                "cannot_go",
            ] {
                if let Some(value) = record.get(field) {
                    println!("{id}.{field}: {value}");
                }
            }
        }
    }

    #[test]
    fn a_mission_whose_effect_is_in_the_primer_says_so() {
        let effect = fixtures().lookup(Mission, "Advise", None).unwrap()["effect"].to_string();
        assert!(
            effect.contains("primer") && effect.contains("lookup_rules"),
            "{effect}"
        );
        let primer = include_str!("primer.md");
        for name in ["Advise", "Public Campaign"] {
            assert!(primer.contains(&format!("\n- {name}")), "{name}");
        }
    }

    /// Every string and object key in `value`, in lower case.
    fn texts(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::String(text) => found.push(text.to_lowercase()),
            Value::Array(items) => items.iter().for_each(|item| texts(item, found)),
            Value::Object(fields) => {
                for (key, value) in fields {
                    found.push(key.to_lowercase());
                    texts(value, found);
                }
            }
            _ => {}
        }
    }

    #[test]
    #[ignore = "needs the installed game's files: run `just check-game`"]
    fn real_files_reveal_nothing_hidden() {
        const NAMES: [&str; 3] = ["dataName", "friendlyName", "display_name"];
        let templates = Templates {
            dir: crate::real_game::templates(),
        };
        let records = templates.read_all().expect("all four files are usable");
        let names = |record: &Record| NAMES.map(|field| text(record, field).to_lowercase());
        let projects = |shown: &dyn Fn(&Record) -> bool| -> Vec<&str> {
            let projects = records.iter().filter(|(t, r)| *t == Project && shown(r));
            projects.map(|(_, r)| text(r, "dataName")).collect()
        };
        let few = vec![
            "Project_PlatformCore",
            "Project_OutpostCore",
            "Project_OutpostMiningComplex",
        ];
        let mid_game = projects(&|r| {
            r["techCategory"] != "Xenology" && r["researchCost"].as_f64().unwrap() <= 5000.0
        });
        let all = projects(&|_| true);

        for (label, visible) in [("few", few), ("mid-game", mid_game), ("all", all)] {
            let s = snapshot(&visible, &[], &[]);
            let view = View::new(&records, Some(&s));
            let is_shown = |entry: &&(TemplateType, Record)| view.shows(entry.0, &entry.1);
            let shown: Vec<_> = records.iter().filter(is_shown).collect();
            let shown_names: HashSet<String> = shown.iter().flat_map(|(_, r)| names(r)).collect();
            // Of names that a shown record shares, only a `dataName` identifies the
            // hidden one.
            let shown_ids: HashSet<String> =
                shown.iter().map(|(_, r)| names(r)[0].clone()).collect();
            let mut hidden = HashSet::new();
            for (t, record) in records.iter().filter(|entry| !is_shown(entry)) {
                let [id, friendly, on_screen] = names(record);
                for name in [&id, &friendly, &on_screen] {
                    let hidden_answer = view.lookup(*t, name).map_err(|e| e.replace(name, "?"));
                    let made_up = view.lookup(*t, "zzz").map_err(|e| e.replace("zzz", "?"));
                    if !shown_names.contains(name) {
                        assert_eq!(hidden_answer, made_up, "{name} is told apart");
                    }
                }
                hidden.extend([id].into_iter().filter(|name| !shown_ids.contains(name)));
                let others = [friendly, on_screen].into_iter();
                hidden.extend(others.filter(|name| !shown_names.contains(name)));
            }

            let (mut leaks, mut without_effects, mut markers) = (Vec::new(), 0, 0);
            for (t, record) in &shown {
                let id = text(record, "dataName");
                let answer = view.lookup(*t, id).expect("a shown record is found");
                if answer.get("effects") != record.get("effects") {
                    without_effects += 1;
                }
                for (field, value) in answer.as_object().unwrap() {
                    // Its own names, and tags that share a module's name.
                    if NAMES.contains(&field.as_str()) || field == "specialRules" {
                        continue;
                    }
                    let mut found = vec![field.to_lowercase()];
                    texts(value, &mut found);
                    markers += found.iter().filter(|t| t.starts_with("hidden ")).count();
                    if found.iter().any(|text| hidden.contains(text)) {
                        leaks.push(format!("{id}.{field}"));
                    }
                }
            }

            let count = |t| shown.iter().filter(|entry| entry.0 == t).count();
            println!(
                "{label}: shown {:?}, {} hidden names, {markers} markers, \
                 {without_effects} without their effects",
                TemplateType::LINKED.map(count),
                hidden.len(),
            );
            assert!(leaks.is_empty(), "hidden names in: {leaks:?}");
            assert_eq!(without_effects, 0, "shown records lost their effects");
        }
    }
}
