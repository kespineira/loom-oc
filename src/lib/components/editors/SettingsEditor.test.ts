import { describe, expect, it, vi } from "vitest";
import { render, fireEvent, screen } from "@testing-library/svelte";
import SettingsEditor from "./SettingsEditor.svelte";

describe("SettingsEditor", () => {
  it("renders empty defaults when config is empty", () => {
    const onChange = vi.fn();
    render(SettingsEditor, { props: { config: {}, onChange } });

    const shell = screen.getByLabelText("Shell") as HTMLInputElement;
    const hostname = screen.getByLabelText("Hostname") as HTMLInputElement;
    const cors = screen.getByLabelText("CORS Domains (comma-separated)") as HTMLTextAreaElement;
    const logLevel = screen.getByLabelText("Log Level") as HTMLSelectElement;

    expect(shell.value).toBe("");
    expect(hostname.value).toBe("");
    expect(cors.value).toBe("");
    expect(logLevel.value).toBe("INFO");
    expect(onChange).not.toHaveBeenCalled();
  });

  it("emits onChange with shell on input", async () => {
    const onChange = vi.fn();
    render(SettingsEditor, { props: { config: {}, onChange } });

    const shell = screen.getByLabelText("Shell") as HTMLInputElement;
    await fireEvent.input(shell, { target: { value: "/bin/zsh" } });

    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith(expect.objectContaining({ shell: "/bin/zsh" }));
  });

  it("preserves the rest of the config when editing a single field", async () => {
    const onChange = vi.fn();
    const config = { shell: "/bin/bash", logLevel: "INFO" as const };
    render(SettingsEditor, { props: { config, onChange } });

    const logLevel = screen.getByLabelText("Log Level") as HTMLSelectElement;
    await fireEvent.change(logLevel, { target: { value: "DEBUG" } });

    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith(expect.objectContaining({ shell: "/bin/bash", logLevel: "DEBUG" }));
  });

  it("nests server changes under server and preserves top-level fields", async () => {
    const onChange = vi.fn();
    const config = { shell: "/bin/zsh" };
    render(SettingsEditor, { props: { config, onChange } });

    const hostname = screen.getByLabelText("Hostname") as HTMLInputElement;
    await fireEvent.input(hostname, { target: { value: "localhost" } });

    expect(onChange).toHaveBeenCalledTimes(1);
    const payload = onChange.mock.calls[0]![0];
    expect(payload).toMatchObject({
      shell: "/bin/zsh",
      server: { hostname: "localhost" },
    });
  });
});
