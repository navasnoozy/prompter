import { NonBlankString, z } from "../../shared/zod";

const ContractVersion = z.literal(2);

export const LaunchAtLoginSchema = z.enum([
  "enabled",
  "disabled",
  "unavailable",
]);

export const AppLifecycleStatusSchema = z.strictObject({
  version: ContractVersion,
  launchAtLogin: LaunchAtLoginSchema,
  mainWindowShown: z.boolean(),
});

export type AppLifecycleStatus = z.infer<typeof AppLifecycleStatusSchema>;

export const MainWindowShownSchema = z.strictObject({
  version: ContractVersion,
});

export const AppLifecycleErrorCodeSchema = z.enum([
  "launch_at_login_unavailable",
  "system_settings_unavailable",
]);

export const AppLifecycleErrorSchema = z.strictObject({
  version: ContractVersion,
  code: AppLifecycleErrorCodeSchema,
  message: NonBlankString,
});

export type AppLifecycleError = z.infer<typeof AppLifecycleErrorSchema>;
