import { invoke } from "@tauri-apps/api/core";

export type Account = {
  user_id: number;
  username: string;
  display_name: string;
  alias: string | null;
  added_at: number;
  last_used: number | null;
  valid: boolean;
  /** Has a sign-in saved in the current alt set. */
  signed_in: boolean;
  is_main: boolean;
  headshot: string | null;
};

export type AltSet = { id: number; name: string };
export type SetsView = { active: number; sets: AltSet[] };

export type GameCard = {
  universe_id: number;
  place_id: number;
  name: string;
  creator: string;
  playing: number;
  likes: number;
  dislikes: number;
  icon: string | null;
};

export type GameDetail = {
  universe_id: number;
  place_id: number;
  name: string;
  description: string;
  creator: string;
  playing: number;
  visits: number;
  favorites: number;
  max_players: number;
  genre: string;
  icon: string | null;
  banner: string | null;
};

export type GameRef = {
  place_id: number;
  universe_id: number | null;
  name: string;
  icon: string | null;
  at: number;
};

export type Server = {
  id: string;
  playing: number;
  max_players: number;
  ping: number | null;
  fps: number | null;
};

export type Target =
  | { kind: "game"; place_id: number }
  | { kind: "server"; place_id: number; job_id: string }
  | { kind: "follow"; user_id: number }
  | { kind: "private"; place_id: number; link_code: string }
  | { kind: "private_access"; place_id: number; access_code: string };

export type Sort = { id: string; title: string; games: GameCard[] };

export type PrivateServer = {
  id: number;
  name: string;
  owner: string;
  playing: number;
  max_players: number;
  access_code: string | null;
};

export type Presence = {
  kind: "offline" | "online" | "in_game" | "studio" | "invisible";
  place_id: number | null;
  universe_id: number | null;
  job_id: string | null;
  location: string;
};

export type Instance = {
  pid: number;
  user_id: number;
  username: string;
  target: Target;
  place_name: string | null;
  place_icon: string | null;
  started_at: number;
  auto_rejoin: boolean;
  low_power: boolean;
  muted: boolean;
  in_server: boolean | null;
  last_active: number;
  cpu: number;
  ram_mb: number;
  fps_cap: number;
  kicked: string | null;
};

export type Outfit = { id: number; name: string; thumb: string | null };

export type Friend = {
  user_id: number;
  name: string;
  display_name: string;
  headshot: string | null;
  presence: number;
  location: string;
  place_id: number | null;
  job_id: string | null;
};

export type Settings = {
  multi_instance: boolean;
  launch_delay_ms: number;
  auto_rejoin: boolean;
  follow_main: boolean;
  low_power_alts: boolean;
  alt_fps: number;
  main_fps: number;
  all_low: boolean;
  eco_mode: boolean;
  auto_arrange: "off" | "tile" | "focus";
  alt_throttle: boolean;
  alt_throttle_pct: number;
  webhook_url: string;
  discord_user_id: string;
  notify_launch: boolean;
  notify_rejoin: boolean;
  kick_sound: boolean;
  island: boolean;
  mute_alts: boolean;
  auto_hop: boolean;
  auto_hop_min_players: number;
  idle_reminder: boolean;
  idle_minutes: number;
  anti_afk_auto: boolean;
  anti_afk_minutes: number;
  close_to_tray: boolean;
  auto_update: boolean;
  accent: "mono" | "ice" | "violet" | "rose" | "mint" | "amber";
  glass: boolean;
  animations: boolean;
  magnetic: boolean;
  spotlight: boolean;
  ambient: boolean;
  dock_magnify: boolean;
  discord_rpc: boolean;
  discord_app_id: string;
  discord_join_button: boolean;
  priority: "below_normal" | "normal" | "above_normal" | "high";
  fps_cap: number | null;
  renderer: "auto" | "d3d11" | "vulkan" | "opengl";
  msaa: number | null;
  texture_quality: number | null;
  quality_level: number | null;
  disable_grass: boolean;
  gray_sky: boolean;
  exclusive_fullscreen: boolean;
  disable_dpi_scale: boolean;
  low_detail_geometry: boolean;
  pause_voxelizer: boolean;
};

export type LaunchReport = {
  results: { user_id: number; ok: boolean; error: string | null }[];
  warning: string | null;
};

export const api = {
  accounts: () => invoke<Account[]>("accounts_list"),
  signIn: () => invoke<number>("account_sign_in"),
  addCookie: (cookie: string) => invoke<number>("account_add_cookie", { cookie }),
  removeAccount: (userId: number) => invoke<void>("account_remove", { userId }),
  setAlias: (userId: number, alias: string | null) => invoke<void>("account_set_alias", { userId, alias }),
  moveAccount: (userId: number, to: number) => invoke<void>("account_move", { userId, to }),
  setMain: (userId: number) => invoke<void>("account_set_main", { userId }),
  befriend: () => invoke<{ made: number; already: number; failed: string[] }>("accounts_befriend"),
  homeFeed: () => invoke<{ personal: Sort[]; popular: Sort[] }>("home_feed"),
  privateServers: (placeId: number) => invoke<PrivateServer[]>("private_servers", { placeId }),
  checkAccounts: () => invoke<void>("accounts_check"),
  friends: (userId: number) => invoke<Friend[]>("friends_online", { userId }),
  outfits: (userId: number) => invoke<Outfit[]>("outfits_list", { userId }),
  wear: (userId: number, outfitId: number) => invoke<void>("outfit_wear", { userId, outfitId }),
  avatar: (userId: number) => invoke<string | null>("avatar_render", { userId }),
  search: (query: string) => invoke<GameCard[]>("games_search", { query }),
  game: (placeId: number) => invoke<GameDetail>("game_detail", { placeId }),
  servers: (placeId: number, cursor: string | null) =>
    invoke<{ servers: Server[]; next: string | null }>("game_servers", { placeId, cursor }),
  library: () => invoke<{ favorites: GameRef[]; recents: GameRef[] }>("library"),
  setFavorite: (game: GameRef, on: boolean) => invoke<void>("favorite_set", { game, on }),
  removeRecent: (placeId: number) => invoke<void>("recent_remove", { placeId }),
  resolveLink: (input: string) => invoke<Target>("resolve_link", { input }),
  launch: (userIds: number[], target: Target) => invoke<LaunchReport>("launch", { userIds, target }),
  instances: () => invoke<Instance[]>("instances_list"),
  kill: (pid: number) => invoke<boolean>("instance_kill", { pid }),
  killAll: () => invoke<void>("instances_kill_all"),
  focus: (pid: number) => invoke<boolean>("instance_focus", { pid }),
  serverHop: (pids: number[]) => invoke<LaunchReport>("server_hop", { pids }),
  setRejoin: (pid: number, on: boolean) => invoke<void>("instance_set_rejoin", { pid, on }),
  setMuted: (pid: number, on: boolean) => invoke<void>("instance_set_muted", { pid, on }),
  tile: (mainFocus: boolean) => invoke<number>("tile_windows", { mainFocus }),
  showClients: (minimize: boolean) => invoke<number>("clients_show", { minimize }),
  trimClients: () => invoke<number>("clients_trim"),
  antiAfkNow: () => invoke<number>("anti_afk_now"),
  webhookTest: () => invoke<void>("webhook_test"),
  islandStats: () => invoke<[number, number, number, number, boolean, boolean]>("island_stats"),
  cancelLaunch: () => invoke<boolean>("launch_cancel"),
  sets: () => invoke<SetsView>("sets_list"),
  createSet: (name: string) => invoke<SetsView>("set_create", { name }),
  switchSet: (id: number) => invoke<SetsView>("set_switch", { id }),
  renameSet: (id: number, name: string) => invoke<SetsView>("set_rename", { id, name }),
  deleteSet: (id: number) => invoke<SetsView>("set_delete", { id }),
  throttleToggle: () => invoke<boolean>("throttle_toggle"),
  islandAction: (action: "tile" | "focus" | "minimize" | "front" | "afk") => invoke<void>("island_action", { action }),
  presence: () => invoke<Record<string, Presence>>("presence_list"),
  settings: () => invoke<Settings>("settings_get"),
  saveSettings: (settings: Settings) => invoke<string | null>("settings_set", { settings }),
  status: () => invoke<{ multi_instance_active: boolean; roblox_running: number }>("status"),
};

export const errText = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong");

export const compact = (n: number) =>
  n >= 1e9 ? (n / 1e9).toFixed(1) + "B" : n >= 1e6 ? (n / 1e6).toFixed(1) + "M" : n >= 1e3 ? (n / 1e3).toFixed(1) + "K" : String(n);

export const accountName = (a: Account) => a.alias || a.display_name || a.username;
