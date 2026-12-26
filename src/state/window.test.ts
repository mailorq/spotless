// SPDX-License-Identifier: GPL-3.0-or-later
import { appWindow, listenToSize, windowFrame } from "../ipc/window";
import { settle } from "../test-fixtures";
import { connectWindow, useWindowStore } from "./window";

vi.mock("../ipc/window", () => ({
  windowFrame: vi.fn(),
  listenToSize: vi.fn(),
  appWindow: { isMaximized: vi.fn() },
}));

let resized: () => void;

beforeEach(() => {
  vi.mocked(windowFrame).mockReturnValue("none");
  vi.mocked(listenToSize).mockImplementation((onChanged) => {
    resized = onChanged;
    return Promise.resolve(vi.fn());
  });
  vi.mocked(appWindow.isMaximized).mockReset().mockResolvedValue(false);
  useWindowStore.setState({ maximized: false });
});

it("knows at the start and after each change of the size whether the window is maximized", async () => {
  vi.mocked(appWindow.isMaximized).mockResolvedValue(true);
  await connectWindow();
  await settle();
  expect(useWindowStore.getState().maximized).toBe(true);

  vi.mocked(appWindow.isMaximized).mockResolvedValue(false);
  resized();
  await settle();
  expect(useWindowStore.getState().maximized).toBe(false);
});

it("asks once more after the changes that came during a question, not for each of them", async () => {
  await connectWindow();
  await settle();
  vi.mocked(appWindow.isMaximized).mockClear();
  const answers: Array<(maximized: boolean) => void> = [];
  vi.mocked(appWindow.isMaximized).mockImplementation(() => new Promise((resolve) => answers.push(resolve)));
  for (let step = 0; step < 20; step += 1) resized();
  expect(answers).toHaveLength(1);
  answers[0]!(false);
  await settle();
  expect(answers).toHaveLength(2);
  answers[1]!(true);
  await settle();
  expect(answers).toHaveLength(2);
  expect(useWindowStore.getState().maximized).toBe(true);
});

it("asks nothing where the system draws the buttons", async () => {
  vi.mocked(windowFrame).mockReturnValue("system");
  vi.mocked(listenToSize).mockClear();
  await connectWindow();
  expect(listenToSize).not.toHaveBeenCalled();
  expect(appWindow.isMaximized).not.toHaveBeenCalled();
});
