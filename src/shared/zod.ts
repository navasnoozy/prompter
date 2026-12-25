import { z } from "zod";

// Zod can turn a schema into code when it runs. Prompter's content policy
// forbids that, so without this setting every start would try it once and
// report a violation. It has to be set before the first schema exists.
z.config({ jitless: true });

export { z };

/** Text with more than white space in it, exactly as it was sent. */
export const NonBlankString = z.string().regex(/\S/);
