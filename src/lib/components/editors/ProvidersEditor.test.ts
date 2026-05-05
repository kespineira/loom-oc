import { describe, expect, it, vi } from "vitest";
import { render, fireEvent, screen } from "@testing-library/svelte";
import ProvidersEditor from "./ProvidersEditor.svelte";

describe("ProvidersEditor", () => {
  it("renders no provider rows when config has no providers", () => {
    const onChange = vi.fn();
    render(ProvidersEditor, { props: { config: {}, onChange } });

    expect(screen.queryByRole("button", { expanded: false })).toBeNull();
    expect(screen.getByPlaceholderText("Provider name (e.g. openai)")).toBeInTheDocument();
    expect(onChange).not.toHaveBeenCalled();
  });

  it("renders existing providers from config", () => {
    const onChange = vi.fn();
    const config = {
      provider: {
        openai: { npm: "@ai-sdk/openai" },
      },
    };
    render(ProvidersEditor, { props: { config, onChange } });

    expect(screen.getByText("openai")).toBeInTheDocument();
    expect(screen.getByText("@ai-sdk/openai")).toBeInTheDocument();
  });

  it("adds a provider via the input + button", async () => {
    const onChange = vi.fn();
    render(ProvidersEditor, { props: { config: {}, onChange } });

    const nameInput = screen.getByPlaceholderText("Provider name (e.g. openai)") as HTMLInputElement;
    const npmInput = screen.getByPlaceholderText("NPM package (optional)") as HTMLInputElement;

    await fireEvent.input(nameInput, { target: { value: "openai" } });
    await fireEvent.input(npmInput, { target: { value: "@ai-sdk/openai" } });

    const addButton = screen.getByRole("button", { name: /Add provider/i });
    await fireEvent.click(addButton);

    expect(onChange).toHaveBeenCalledTimes(1);
    const payload = onChange.mock.calls[0]![0];
    expect(payload.provider).toBeDefined();
    expect(payload.provider.openai).toEqual({ npm: "@ai-sdk/openai" });
  });

  it("removes a provider when its remove button is clicked", async () => {
    const onChange = vi.fn();
    const config = {
      provider: {
        openai: { npm: "@ai-sdk/openai" },
        anthropic: { npm: "@ai-sdk/anthropic" },
      },
    };
    render(ProvidersEditor, { props: { config, onChange } });

    // expand the openai provider
    await fireEvent.click(screen.getByText("openai"));

    const removeButton = screen.getByRole("button", { name: /Remove provider/i });
    await fireEvent.click(removeButton);

    expect(onChange).toHaveBeenCalledTimes(1);
    const payload = onChange.mock.calls[0]![0];
    expect(payload.provider).toBeDefined();
    expect(payload.provider.openai).toBeUndefined();
    expect(payload.provider.anthropic).toEqual({ npm: "@ai-sdk/anthropic" });
  });

  it("preserves other top-level config fields when adding a provider", async () => {
    const onChange = vi.fn();
    const config = { shell: "/bin/zsh" };
    render(ProvidersEditor, { props: { config, onChange } });

    const nameInput = screen.getByPlaceholderText("Provider name (e.g. openai)") as HTMLInputElement;
    await fireEvent.input(nameInput, { target: { value: "openai" } });
    await fireEvent.click(screen.getByRole("button", { name: /Add provider/i }));

    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith(
      expect.objectContaining({
        shell: "/bin/zsh",
        provider: expect.objectContaining({ openai: expect.any(Object) }),
      }),
    );
  });
});
