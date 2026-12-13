// Migrate old palette IDs without exposing them in the theme picker.
export function readAppearance(value: string | null): "light" | "dark" | "system" {
  switch (value) {
    case "light":
    case "dark":
    case "system":
      return value;
    case "atlas":
    case "moss":
    case "minimal":
      return "light";
    case "cyberpunk":
    case "industrial":
    case "forge":
    case "noir":
      return "dark";
    default:
      return "system";
  }
}
