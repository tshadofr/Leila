export function versionName(version?: string) {
  const short = version ? version.split(".").slice(0, 2).join(".") : "2.5";
  return `Leila v${short}`;
}
