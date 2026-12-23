// SPDX-License-Identifier: GPL-3.0-or-later
import { call } from "./invoke";

/** Shows the folder of the log in the file manager of the system. */
export const openLogFolder = () => call<null>("log_open_folder");
