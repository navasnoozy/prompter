import { z } from "../../shared/zod";

/** `system` follows the appearance that macOS is set to. */
export const ThemeSchema = z.enum(["system", "light", "dark"]);

export type Theme = z.infer<typeof ThemeSchema>;
