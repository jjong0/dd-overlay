// Mirrors src-tauri/src/model (camelCase serde).

export interface Named {
  id: string;
  name: string;
}

export interface Quirk {
  id: string;
  name: string;
  positive: boolean;
  disease: boolean;
  locked: boolean;
  effects: string[];
}

export interface Skill {
  id: string;
  name: string;
  level: number;
}

export interface Trinket {
  id: string;
  name: string;
  rarity: Named;
  effects: string[];
}

export interface Resistance {
  id: string;
  name: string;
  value: number;
}

export interface BaseStats {
  maxHp: number;
  dodge: number;
  prot: number;
  speed: number;
  crit: number;
  dmgLow: number;
  dmgHigh: number;
  weapon: Named;
  armour: Named;
}

export interface Part {
  source: string;
  text: string;
}

export interface StatLine {
  key: string;
  label: string;
  base: number;
  value: number;
  unit: string;
  parts: Part[];
}

export interface SkillStats {
  id: string;
  name: string;
  level: number;
  kind: string;
  accuracy: number | null;
  crit: number | null;
  dmgLow: number | null;
  dmgHigh: number | null;
  dmgMod: number | null;
  heal: [number, number] | null;
  launch: string;
  target: string;
}

export interface FinalStats {
  context: string;
  stats: StatLine[];
  resistances: StatLine[];
  extras: Part[];
  conditional: Part[];
  skills: SkillStats[];
}

export interface Hero {
  id: string;
  name: string;
  class: Named;
  level: number;
  resolveXp: number;
  nextLevelXp: number | null;
  stress: number;
  hp: number;
  weaponRank: number;
  armourRank: number;
  stats: BaseStats | null;
  affliction: Named | null;
  virtue: Named | null;
  building: Named | null;
  quirks: Quirk[];
  diseases: Quirk[];
  combatSkills: Skill[];
  campingSkills: Skill[];
  trinkets: Trinket[];
  resistances: Resistance[];
  kills: number;
  deathsDoorVisited: boolean;
  finalStats: FinalStats | null;
}

export interface Currency {
  id: string;
  name: string;
  amount: number;
}

export interface Estate {
  name: string;
  gameMode: string;
  inRaid: boolean;
  raidDungeon: Named | null;
  wallet: Currency[];
  rosterCount: number;
  saveTime: string;
}

export interface Goal {
  id: string;
  label: string;
  current: number;
  target: number;
}

export interface Quest {
  name: string;
  kind: string;
  length: Named;
  difficulty: Named;
  goals: Goal[];
}

export interface Item {
  kind: string;
  id: string;
  name: string;
  amount: number;
}

export interface MapInfo {
  roomsTotal: number;
  roomsVisited: number;
  roomsScouted: number;
  corridorsTotal: number;
  corridorsVisited: number;
  location: string;
  locationIsRoom: boolean;
}

export interface Enemy {
  rank: number;
  size: number;
  class: string;
  name: string;
  hp: number;
  maxHp: number | null;
  corpse: boolean;
}

export interface Battle {
  round: number;
  monstersSurprised: boolean;
  partySurprised: boolean;
  enemies: Enemy[];
}

export interface RaidStats {
  roomsVisited: number;
  battles: number;
  monstersDefeated: number;
  curios: number;
  hallwaySteps: number;
}

export interface CurioAdvice {
  area: string;
  here: boolean;
  id: string;
  name: string;
  verdict: "use" | "avoid" | "caution" | "ok" | "ignore";
  item: Named | null;
  text: string;
  good: number;
  bad: number;
  details: string[];
  neverUse: string[];
}

export interface Raid {
  dungeon: Named;
  quest: Quest;
  torch: number;
  torchLevel: string;
  party: string[];
  supplies: Item[];
  loot: Item[];
  gold: number;
  map: MapInfo | null;
  battle: Battle | null;
  stats: RaidStats;
  curios: CurioAdvice[];
}

export interface Chance {
  label: string;
  chance: number;
}

export interface AttackCell {
  hit: number;
  crit: number;
  dmgLow: number;
  dmgHigh: number;
  critDmg: number;
  expected: number;
  kill: number;
  effects: Chance[];
  bonuses: string[];
}

export interface AttackRow {
  skillId: string;
  name: string;
  level: number;
  usable: boolean;
  note: string;
  aoe: boolean;
  cells: (AttackCell | null)[];
}

export interface HeroCombat {
  id: string;
  name: string;
  rank: number;
  hp: number;
  speed: number;
  skills: AttackRow[];
  actsBefore: number[];
}

export interface ThreatCell {
  hit: number;
  crit: number;
  dmgLow: number;
  dmgHigh: number;
  critDmg: number;
  stress: number;
  zeroHp: number;
  death: number | null;
  effects: Chance[];
}

export interface ThreatRow {
  skillId: string;
  name: string;
  usable: boolean;
  aoe: boolean;
  cells: (ThreatCell | null)[];
}

export interface EnemyCombat {
  rank: number;
  size: number;
  name: string;
  hp: number;
  maxHp: number | null;
  corpse: boolean;
  stunned: boolean;
  types: string[];
  dodge: number;
  prot: number;
  speed: number;
  resist: [string, number][];
  threats: ThreatRow[];
}

export interface CombatView {
  round: number;
  heroes: HeroCombat[];
  enemies: EnemyCombat[];
  assumptions: string[];
}

export type Preset = "safe" | "balanced" | "fast";

export interface Metrics {
  win: number;
  death: number;
  dd: number;
  hpLoss: number;
  stress: number;
  rounds: number;
}

export interface Candidate {
  label: string;
  skillId: string | null;
  metrics: Metrics;
  score: number;
  reasons: string[];
}

export interface Advice {
  round: number;
  preset: Preset;
  presetLabel: string;
  actorId: string | null;
  actorName: string | null;
  candidates: Candidate[];
  simsPerCandidate: number;
  elapsedMs: number;
  warnings: string[];
  message: string | null;
}

export interface PartySlot {
  rank: number;
  heroId: string;
  name: string;
  className: string;
  level: number;
  usable: string[];
}

export interface SupplyLine {
  id: string;
  name: string;
  amount: number;
  cost: number;
  reason: string;
}

export interface Expedition {
  questId: string;
  questLabel: string;
  reward: string;
  party: PartySlot[];
  partyNotes: string[];
  supplies: SupplyLine[];
  supplyCost: number;
  alternatives: string[];
}

export interface RecruitAdvice {
  name: string;
  className: string;
  level: number;
  quirks: string[];
  score: number;
  recommend: boolean;
  reasons: string[];
}

export interface TrinketMove {
  trinket: string;
  rarity: string;
  to: string | null;
  from: string | null;
  effects: string;
}

export interface Todo {
  kind: "stress" | "sanitarium" | "upgrade";
  heroId: string;
  text: string;
  detail: string;
  cost: number;
  priority: number;
  affordable: boolean;
}

export interface TownAdvice {
  gold: number;
  plannedCost: number;
  expedition: Expedition | null;
  todos: Todo[];
  recruits: RecruitAdvice[];
  trinketMoves: TrinketMove[];
  notes: string[];
}

export interface GameState {
  estate: Estate | null;
  heroes: Hero[];
  raid: Raid | null;
  combat: CombatView | null;
  townAdvice: TownAdvice | null;
  /** Roster ids of dead heroes (kept in the save by the game) */
  fallen: string[];
  gamedataLoaded: boolean;
  warnings: string[];
  updatedAt: string;
}

export interface StateUpdate {
  state: GameState;
  summary: string[];
}

export interface GameDataInfo {
  root: string;
  heroClasses: number;
  quirks: number;
  trinkets: number;
  buffs: number;
  strings: number;
  names: number;
  warnings: string[];
  loadMs: number;
}

export interface GameDataStatus {
  state: "" | "loading" | "ready" | "error" | "missing";
  info: GameDataInfo | null;
  error: string | null;
}
