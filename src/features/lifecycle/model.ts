import { NonBlankString, z } from "../../shared/zod";

const ContractVersion = z.literal(1);

export const LaunchAtLoginSchema = z.enum([
  "enabled",
  "disabled",
  "unavailable",
]);

export const AppLifecycleStatusSchema = z.strictObject({
  version: ContractVersion,
  launchAtLogin: LaunchAtLoginSchema,
  mainWindowVisible: z.boolean(),
});

export type AppLifecycleStatus = z.infer<typeof AppLifecycleStatusSchema>;

export const MainWindowVisibilitySchema = z.strictObject({
  version: ContractVersion,
  visible: z.boolean(),
});

export const AppLifecycleErrorSchema = z.strictObject({
  version: ContractVersion,
  code: z.literal("launch_at_login_unavailable"),
  message: NonBlankString,
});

export type AppLifecycleError = z.infer<typeof AppLifecycleErrorSchema>;
