import type { BindingDescriptor, BindingSlot } from "./types";

export const BINDINGS: readonly BindingDescriptor[] = [
    { slot: "leftClickKey", label: "Left click" },
    { slot: "middleClickKey", label: "Middle click" },
    { slot: "rightClickKey", label: "Right click" },
];

export const BINDING_SLOTS: readonly BindingSlot[] = BINDINGS.map(
    (binding) => binding.slot,
);

export function bindingLabel(slot: BindingSlot): string {
    const binding = BINDINGS.find((candidate) => candidate.slot === slot);
    return binding?.label ?? "Mouse button";
}
