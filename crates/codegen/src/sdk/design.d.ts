/** Straight-alpha sRGB color. Each channel is an integer from 0 through 255. */
export type DesignColor = [number, number, number, number];
/** Edge behavior when a parent frame resizes. */
export type DesignConstraint = "start" | "end" | "center" | "both" | "scale";
/** One procedural color ramp or UV-aligned PNG overlay. */
export interface DesignNoiseLayer {
    frequency?: number;
    octaves?: number;
    seed?: number;
    roughness?: number;
    lacunarity?: number;
    distortion?: number;
    low?: DesignColor;
    high?: DesignColor;
    opacity?: number;
    texture?: string | null;
    mask?: boolean;
}
/** Deterministic base noise and back-to-front layers. */
export interface DesignNoise {
    size?: [number, number];
    frequency?: number;
    octaves?: number;
    seed?: number;
    roughness?: number;
    low?: DesignColor;
    high?: DesignColor;
    baked?: string | null;
    layers?: DesignNoiseLayer[];
}
/** A solid or linear gradient fill, or a layered noise texture. */
export type DesignFill = {
    solid: DesignColor;
} | {
    linear: {
        start: DesignColor;
        end: DesignColor;
        angle: number;
    };
} | {
    noise: DesignNoise;
};
/** A patch to the saved properties of an existing design element, in design pixels.
 * Omitted fields retain their values. Supplied objects replace the corresponding property.
 */
export interface DesignPatch {
    element?: "frame" | "rectangle" | "ellipse" | "line" | "text" | "image" | "group";
    size?: [number, number];
    fill?: DesignFill;
    stroke?: {
        color?: DesignColor;
        width?: number;
    };
    corner?: number;
    shadow?: {
        color?: DesignColor;
        offset?: [number, number];
        blur?: number;
    } | null;
    blur?: number;
    text?: string;
    font_size?: number;
    text_color?: DesignColor;
    text_align?: "start" | "center" | "end";
    text_wrap?: number;
    text_auto_fit?: boolean;
    text_auto_height?: boolean;
    png?: string | null;
    layout?: {
        horizontal?: boolean;
        enabled?: boolean;
        gap?: number;
        padding?: [number, number, number, number];
        align?: number;
    };
    constraints?: [DesignConstraint, DesignConstraint];
    clips_content?: boolean;
    appearance?: {
        active?: boolean;
        anchor?: [number, number];
        skew?: [number, number];
        color?: DesignColor;
        opacity?: number;
        layer?: number;
    };
}
