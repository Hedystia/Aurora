import { AssetBundle, AudioClip, Resources, SpriteFrame } from "./resources.js";
export { AssetBundle, AudioClip, LoadedAudioClip, LoadedSpriteFrame, Resources, SpriteFrame, registerScriptResources } from "./resources.js";
export type { AudioClipCallback, BundleAssets, BundleCallback, BundleProgressCallback, PrefabCallback, SpriteFrameCallback } from "./resources.js";
import { EventCallback, EventTarget, Input, PointerPhase, ScriptEvent } from "./events.js";
import { ScheduledCallback } from "./scheduler.js";
import type { DesignPatch } from "./design.js";
export type { DesignColor, DesignConstraint, DesignFill, DesignNoise, DesignNoiseLayer, DesignPatch } from "./design.js";
export { EventPhase, EventTarget, Input, InputEventType, InputRouter, KeyCode, PointerEventType, ScriptEvent, input } from "./events.js";
export type { EventCallback } from "./events.js";
export type { PointerPhase } from "./events.js";
export type { ScheduledCallback } from "./scheduler.js";
export interface Property {
    type: "number" | "integer" | "boolean" | "string" | "text" | "vector2" | "vector3" | "size" | "rect" | "color" | "bitmask" | "enum" | "node" | "prefab" | "audio_clip" | "sprite_frame" | "number_array" | "boolean_array" | "string_array" | "node_array" | "component";
    tooltip?: string;
    component?: string;
    choices?: string[];
    readonly?: boolean;
    node_filter?: "text" | "image" | "design";
    min?: number;
    max?: number;
    step?: number;
    group?: string;
    slider?: boolean;
}
export interface ComponentMetadata {
    props: Record<string, Property>;
}
export declare function registerComponent(entry: [string, ComponentMetadata]): [string, ComponentMetadata];
export type ComponentConstructor<T extends Component> = abstract new () => T;
export declare class Node {
    x: number;
    y: number;
    changed: boolean;
    private sceneIndex;
    private sceneCommands;
    bindScene(index: number, commands: SceneCommands): void;
    get name(): string;
    get parent(): NodeRef | null;
    setActive(visible: boolean): void;
    setText(value: string): void;
    /**
     * Applies authored design properties to the node bound to this component.
     * @param patch Properties to replace.
     */
    setDesign(patch: DesignPatch): void;
    addComponent(type: string | ComponentConstructor<Component>): void;
    removeComponent(component: Component): void;
    getComponent<T extends Component>(type: ComponentConstructor<T>): T | null;
    getComponent(name: string): Component | null;
    getComponents<T extends Component>(type: ComponentConstructor<T>): T[];
    getComponents(name: string): Component[];
    on(type: string, callback: EventCallback, capture?: boolean): EventCallback;
    once(type: string, callback: EventCallback, capture?: boolean): EventCallback;
    off(type: string, callback?: EventCallback, capture?: boolean): void;
    emit(type: string, value?: number): void;
    dispatchEvent(event: ScriptEvent): void;
    /** Returns a script reference for this node when it is bound to a scene. */
    nodeRef(): NodeRef | null;
    get children(): NodeRef[];
    get childCount(): number;
    removeFromParent(): void;
    getChildByName(name: string): NodeRef | null;
    getChildByPath(path: string): NodeRef | null;
    setPosition(x: number, y: number): void;
    /** Local Z position of a spatial node, or zero for a 2D node. */
    get z(): number;
    /** World-space translation of a spatial node. */
    get worldPosition(): [number, number, number];
    /** World-space Euler rotation in degrees. */
    get worldRotation(): [number, number, number];
    /** @internal Updates the cached Z position from a host transform stream. */
    set z(value: number);
    get scaleX(): number;
    set scaleX(value: number);
    get scaleY(): number;
    set scaleY(value: number);
    /** Local rotation in degrees. */
    get angle(): number;
    set angle(value: number);
    setScale(x: number, y: number): void;
    /** Sets the local rotation. The value is in degrees. */
    setAngle(angle: number): void;
}
export declare class NodeHandle {
    readonly low: number;
    readonly high: number;
    constructor(low: number, high: number);
}
export declare class RigidBody2D {
    changed: boolean;
    vx: number;
    vy: number;
    setLinearVelocity(x: number, y: number): void;
}
/** Script handle for an authored spatial cuboid body. */
export declare class RigidBody3D {
    changed: boolean;
    angularChanged: boolean;
    vx: number;
    vy: number;
    vz: number;
    avx: number;
    avy: number;
    avz: number;
    setLinearVelocity(x: number, y: number, z: number): void;
    /** Sets angular velocity in degrees per second. */
    setAngularVelocity(x: number, y: number, z: number): void;
}
export declare class Collider2D {
    readonly node: NodeHandle;
    constructor(node: NodeHandle);
}
/** Peer handle delivered with a spatial contact. */
export declare class Collider3D {
    readonly node: NodeHandle;
    /** True when either collider in the pair is a trigger. */
    readonly trigger: boolean;
    constructor(node: NodeHandle, trigger?: boolean);
}
/** Result of a world-space raycast. */
export declare class RaycastHit3D {
    readonly distance: number;
    readonly normal: [number, number, number];
    readonly node: NodeHandle | null;
    constructor(distance: number, normal: [number, number, number], node: NodeHandle | null);
}
export declare class AudioSource {
    pending: number;
    pendingHandle: number;
    playClip(clip: AudioClip): void;
    playOneShot(index: number): void;
}
/** @internal Registers the authored scene order before script instances are constructed. */
export declare function registerScriptScenes(names: string[]): void;
export declare class Director {
    action: number;
    scene: number;
    camera: number;
    pause(): void;
    resume(): void;
    showLoading(): void;
    hideLoading(): void;
    /** Renders the scene through a camera node, like a scripted loading screen view. */
    setCamera(node: number | NodeRef): void;
    /** Returns to the camera selected in the scene. */
    useSceneCamera(): void;
    loadScene(name: string): boolean;
    changeScene(index: number): void;
}
type AssetLoadType = 1 | 2 | 3;
/** @internal Backward-compatible alias for the sprite resolver. */
export declare function resolveSpriteLoad(requestId: number, handle: number, failed: boolean): void;
/** @internal Resolves one on-demand asset import delivered by the host. */
export declare function resolveAssetLoad(requestId: number, handle: number, failed: boolean, type: AssetLoadType): void;
/** @internal Drops unresolved asset imports during teardown. */
export declare function clearAssetLoads(): void;
/** @internal Delivers one overlap hit to the owning component. */
export declare function dispatchOverlapHit(request: number, reference: number, last: boolean): void;
/** @internal Caches one authored world transform stream. */
export declare function setScriptWorldTransform(reference: number, field: "position" | "rotation", value: [number, number, number]): void;
/** @internal Delivers one raycast result to the owning callback. */
export declare function dispatchRaycastResult(distance: number, missed: boolean, normal: [number, number, number], request: number): void;
export declare class SceneEdit {
    kind: number;
    target: number;
    x: number;
    y: number;
    constructor(kind: number, target: number, x: number, y: number);
}
export declare class SceneCommands {
    edits: SceneEdit[];
    cursor: number;
    private prefabs;
    clear(): void;
    private push;
    move(node: number, x: number, y: number): void;
    scale(node: number, x: number, y: number): void;
    rotate(node: number, angle: number): void;
    show(node: number, visible: boolean): void;
    frame(node: number, frame: number): void;
    setSpriteFrame(node: NodeRef, frame: SpriteFrame): void;
    private queueChunks;
    /** @internal Allocates a new request identity shared by all host requests. */
    requestId(): number;
    /** Requests an on-demand PNG import. The callback runs on a later resource phase. */
    loadSprite(path: string, callback: (error: Error | null, frame: SpriteFrame | null) => void): void;
    /** Requests an on-demand audio import. */
    loadAudio(path: string, callback: (error: Error | null, clip: AudioClip | null) => void): void;
    /** Requests an on-demand prefab import. */
    loadPrefabFile(path: string, callback: (error: Error | null, prefab: Prefab | null) => void): void;
    /** Requests a world-space raycast; the result arrives as a component event. */
    raycast(origin: [number, number, number], direction: [number, number, number], distance: number): void;
    /** @internal Sends a raycast or shape cast with a preallocated request identity. */
    raycastWith(request: number, origin: [number, number, number], direction: [number, number, number], distance: number, halfExtents?: [number, number, number]): void;
    /** Requests a box overlap query; hits arrive as component events. */
    overlap(halfExtents: [number, number, number], position: [number, number, number]): void;
    /** @internal Sends an overlap query with a preallocated request identity. */
    overlapWith(request: number, halfExtents: [number, number, number], position: [number, number, number]): void;
    /** Releases one on-demand asset handle. */
    releaseAsset(handle: number): void;
    setText(node: number, value: string): void;
    /**
     * Queues a validated design patch for the end of the current callback.
     * @param node Runtime reference to a design element.
     * @param patch Authored properties to replace.
     * @throws When the encoded patch exceeds the queue capacity.
     */
    setDesign(node: number, patch: DesignPatch): void;
    /** Persists one project config value as `name\0value` UTF-8 bytes. */
    setConfig(name: string, value: string): void;
    sound(clip: number): void;
    bestScore(score: number): void;
    addComponent(node: number, type: string | ComponentConstructor<Component>): void;
    removeComponent(node: number, component: Component): void;
    registerPrefab(path: string, assetIndex: number): void;
    loadPrefab(path: string): Prefab | null;
    createNode(parent?: NodeRef): NodeRef;
    instantiate(prefab: Prefab, parent?: NodeRef): NodeRef;
    private create;
    reparent(node: number, parent: NodeRef | null): void;
    destroy(node: number): void;
}
/**
 * Scene-wide asset manager for code that is not tied to one component.
 *
 * Handles resolve from the same catalog as `Component.resources`. Bundle-wide
 * preload and load callbacks share the fixed resource phase, and `release`
 * drops the bundle's script handles without touching scene-owned asset data.
 */
export declare class AssetManager {
    private readonly resources;
    private readonly bundles;
    /** Returns a cached directory-scoped view of the current scene catalog. */
    bundle(root?: string): AssetBundle;
    /** Resolves every asset in a bundle and calls back with the bundle. */
    loadBundle(root: string, callback: (error: Error | null, bundle: AssetBundle | null) => void): AssetBundle;
    preloadBundle(root: string, callback: (error: Error | null, bundle: AssetBundle | null) => void): AssetBundle;
    releaseBundle(root: string): void;
    getAudioClip(path: string): AudioClip | null;
    getSpriteFrame(path: string): SpriteFrame | null;
    getPrefab(path: string): Prefab | null;
    requireAudioClip(path: string): AudioClip;
    requireSpriteFrame(path: string): SpriteFrame;
    loadAudioClip(path: string, callback: (error: Error | null, clip: AudioClip | null) => void): void;
    loadSpriteFrame(path: string, callback: (error: Error | null, frame: SpriteFrame | null) => void): void;
    loadSpriteFile(path: string, callback: (error: Error | null, frame: SpriteFrame | null) => void): void;
    loadAudioFile(path: string, callback: (error: Error | null, clip: AudioClip | null) => void): void;
    loadPrefabFile(path: string, callback: (error: Error | null, prefab: Prefab | null) => void): void;
    /** Releases any on-demand asset handle. */
    releaseAssetHandle(handle: number): void;
    loadPrefab(path: string, callback: (error: Error | null, prefab: Prefab | null) => void): void;
    preloadAudioClip(path: string, callback: (error: Error | null, clip: AudioClip | null) => void): void;
    preloadSpriteFrame(path: string, callback: (error: Error | null, frame: SpriteFrame | null) => void): void;
    preloadPrefab(path: string, callback: (error: Error | null, prefab: Prefab | null) => void): void;
    releaseAudioClip(path: string): void;
    releaseSpriteFrame(path: string): void;
    releaseAll(): void;
    cancelLoads(): void;
    get pendingCount(): number;
    /** @internal Advances one global asset callback per simulation tick. */
    _advance(): void;
    /** @internal Drops manager handles when a scene starts. */
    _reset(): void;
}
/** Global asset manager for bundle and non-component resource work. */
export declare const assetManager: AssetManager;
/** Host-pushed key/value state. Values arrive once per scene start. */
declare class KeyValueStore {
    private readonly values;
    private readonly pending;
    /** Returns the stored value or null when the host did not supply the key. */
    get(name: string): string | null;
    /** @internal Stores one config value locally. */
    set(name: string, value: string): void;
    /** @internal Clears cached values before a new scene's configuration arrives. */
    reset(): void;
    /** @internal Accumulates one `name\0value` chunk stream from the host. */
    chunk(operation: number, entry: number, bytes: number[]): void;
}
/** Project-scoped config values supplied by the host. Writes persist through the host. */
export declare const config: KeyValueStore;
/** Host-only secret values supplied by the host. Secrets cannot be written from scripts. */
export declare const secrets: KeyValueStore;
export declare class NodeRef {
    readonly index: number;
    private readonly commands;
    constructor(index: number, commands: SceneCommands);
    get name(): string;
    get x(): number;
    get y(): number;
    /** Local Z position of a spatial node, or zero for a 2D node. */
    get z(): number;
    /** World-space translation of a spatial node. */
    get worldPosition(): [number, number, number];
    /** World-space Euler rotation in degrees. */
    get worldRotation(): [number, number, number];
    get scaleX(): number;
    set scaleX(value: number);
    get scaleY(): number;
    set scaleY(value: number);
    /** Local rotation in degrees. */
    get angle(): number;
    set angle(value: number);
    setScale(x: number, y: number): void;
    /** Sets the local rotation. The value is in degrees. */
    setAngle(angle: number): void;
    get parent(): NodeRef | null;
    addComponent(type: string | ComponentConstructor<Component>): void;
    removeComponent(component: Component): void;
    getComponent<T extends Component>(type: ComponentConstructor<T>): T | null;
    getComponent(name: string): Component | null;
    getComponents<T extends Component>(type: ComponentConstructor<T>): T[];
    getComponents(name: string): Component[];
    on(type: string, callback: EventCallback, capture?: boolean): EventCallback;
    once(type: string, callback: EventCallback, capture?: boolean): EventCallback;
    off(type: string, callback?: EventCallback, capture?: boolean): void;
    emit(type: string, value?: number): void;
    dispatchEvent(event: ScriptEvent): void;
    get children(): NodeRef[];
    get childCount(): number;
    getChildByName(name: string): NodeRef | null;
    getChildByPath(path: string): NodeRef | null;
    setPosition(x: number, y: number): void;
    setActive(visible: boolean): void;
    setText(value: string): void;
    /**
     * Applies authored design properties to this node.
     * @param patch Properties to replace.
     */
    setDesign(patch: DesignPatch): void;
    setSpriteFrame(frame: SpriteFrame): void;
    setParent(parent: NodeRef | null): void;
    removeFromParent(): void;
    destroy(): void;
}
export declare class Prefab {
    readonly path: string;
    readonly assetIndex: number;
    constructor(path: string, assetIndex?: number);
}
/** A prefab imported from disk on demand rather than the scene catalog. */
export declare class LoadedPrefab extends Prefab {
    readonly handle: number;
    constructor(path: string, handle: number);
}
export declare class TextRef extends NodeRef {
    get content(): string;
    set content(value: string);
}
export declare class ImageRef extends NodeRef {
}
/** Reference to a Figma-style design element node. */
export declare class DesignRef extends NodeRef {
}
export declare const Ref: {
    readonly Node: typeof NodeRef;
    readonly Text: typeof TextRef;
    readonly Image: typeof ImageRef;
    readonly Design: typeof DesignRef;
    readonly Prefab: typeof Prefab;
    readonly AudioClip: typeof AudioClip;
    readonly SpriteFrame: typeof SpriteFrame;
};
export declare class NodePool {
    private available;
    private checked;
    constructor(slots: number[]);
    get(): number;
    reset(scene: SceneCommands, slot: number, x: number, y: number): void;
    put(scene: SceneCommands, slot: number): void;
}
export declare class Integer {
}
export declare class Text {
}
export declare class Vector2 {
    x: number;
    y: number;
    constructor(x?: number, y?: number);
}
export declare class Vector3 {
    x: number;
    y: number;
    z: number;
    constructor(x?: number, y?: number, z?: number);
}
export declare class Size {
}
export declare class Rect {
}
export declare class Color {
}
export declare class Bitmask {
}
export declare class Image {
}
export declare class Component {
    readonly node: Node;
    readonly audio: AudioSource;
    readonly body: RigidBody2D;
    readonly body3d: RigidBody3D;
    readonly director: Director;
    readonly scene: SceneCommands;
    readonly resources: Resources;
    /** Subscribe to keyboard or touch events delivered to this component. */
    readonly input: Input;
    /** Custom events scoped to this component. */
    readonly events: EventTarget;
    private readonly scheduler;
    private readonly scriptTimers;
    private scriptTime;
    schedule(callback: ScheduledCallback, interval?: number, repeat?: number, delay?: number): void;
    scheduleOnce(callback: ScheduledCallback, delay?: number): void;
    unschedule(callback: ScheduledCallback): void;
    unscheduleAllCallbacks(): void;
    /** @internal Called by the wire scheduler phase. */
    _tickScheduler(dt: number): void;
    /** @internal Schedules a global timer against simulation time. */
    _scheduleScriptTimer(callback: () => void, delay: number, interval: number | null): number;
    /** @internal Cancels a global timer owned by this component. */
    _clearScriptTimer(id: number): void;
    /** @internal Returns simulation time for requestAnimationFrame callbacks. */
    _scriptTimeMilliseconds(): number;
    /** @internal Delivers a resource completion in its own callback transaction. */
    _tickResources(): void;
    /** @internal Routes one player key notification. */
    _dispatchKeyDown(key: number): void;
    /** @internal Routes one player key release. */
    _dispatchKeyUp(key: number): void;
    /** @internal Routes one player touch notification. */
    _dispatchTouchStart(x?: number, y?: number, pointerId?: number): void;
    /** @internal Routes one mouse wheel notification. */
    _dispatchWheel(deltaX: number, deltaY: number): void;
    /** @internal Routes a pointer phase to input subscriptions and legacy callbacks. */
    _dispatchTouch(phase: PointerPhase, x: number, y: number, pointerId: number): void;
    /** @internal Releases listeners and timers on destruction. */
    _clearScriptServices(): void;
    getComponent<T extends Component>(type: ComponentConstructor<T>): T | null;
    getComponent(name: string): Component | null;
    getComponents<T extends Component>(type: ComponentConstructor<T>): T[];
    getComponents(name: string): Component[];
    enabled: boolean;
    private _active;
    get enabledInHierarchy(): boolean;
    _setLifecycleActive(active: boolean): void;
    onLoad(): void;
    onEnable(): void;
    onDisable(): void;
    onDestroy(): void;
    start(): void;
    update(dt: number): void;
    fixedUpdate(dt: number): void;
    lateUpdate(_dt: number): void;
    onStart(): void;
    onUpdate(_dt: number): void;
    onFixedUpdate(_dt: number): void;
    onKeyDown(_key: number): void;
    onKeyUp(_key: number): void;
    onTouchStart(): void;
    onTouchMove(_event: ScriptEvent): void;
    onTouchEnd(_event: ScriptEvent): void;
    onTouchCancel(_event: ScriptEvent): void;
    onBeginContact(_other: Collider2D): void;
    onEndContact(_other: Collider2D): void;
    onBeginContact3D(_other: Collider3D): void;
    onEndContact3D(_other: Collider3D): void;
    /** Requests a world-space raycast. The result arrives on a later tick. */
    raycast(origin: [number, number, number], direction: [number, number, number], distance: number, callback: (hit: RaycastHit3D | null) => void): void;
    /** Requests a box shape cast. The result arrives as a raycast callback. */
    shapeCast(halfExtents: [number, number, number], origin: [number, number, number], direction: [number, number, number], distance: number, callback: (hit: RaycastHit3D | null) => void): void;
    /** Requests a box overlap query. Each hit arrives through `onOverlapHit`. */
    overlap(halfExtents: [number, number, number], position: [number, number, number]): void;
    /** Called for each box overlap hit. `last` marks the final hit or an empty result. */
    onOverlapHit(_node: NodeHandle | null, _last: boolean): void;
    /** @internal Consumes one overlap callback request. */
    _takeOverlap(request: number): boolean;
    private readonly overlapRequests;
    private readonly raycastCallbacks;
    /** @internal Consumes one raycast callback. */
    _takeRaycast(request: number): ((hit: RaycastHit3D | null) => void) | null;
    onAnimationEvent(_code: number): void;
    onBestScore(_score: number): void;
}
type PrefabFactory = (references: number[]) => Component;
type PrefabBuilder = (references: number[]) => Component[];
/** @internal Selects the binding that owns subscriptions and queued edits for this callback. */
/** @internal Dispatches one player hit result under the current callback owner. */
export declare function dispatchPointerEvent(owner: Component, reference: number, phase: PointerPhase, x: number, y: number, pointerId: number, nodeX?: number, nodeY?: number): void;
/** @internal Dispatches one wheel event to a hit node and its ancestors. */
export declare function dispatchWheelEvent(owner: Component, reference: number, deltaX: number, deltaY: number): void;
export declare function setScriptCallbackOwner(component: Component | null): void;
/** Schedules a one-shot callback in simulation milliseconds. */
export declare function auroraSetTimeout<Arguments extends unknown[]>(callback: (...args: Arguments) => void, delay?: number, ...args: Arguments): number;
/** Schedules a repeating callback in simulation milliseconds. */
export declare function auroraSetInterval<Arguments extends unknown[]>(callback: (...args: Arguments) => void, delay?: number, ...args: Arguments): number;
/** Cancels a one-shot or repeating simulation timer. */
export declare function auroraClearTimer(id: number | undefined): void;
/** Schedules a callback for the next simulation frame. */
export declare function auroraRequestAnimationFrame(callback: (timestamp: number) => void): number;
export declare function bindScriptScene(nodes: string[], parents: number[], instances: Component[], owners: number[], names: string[], prefabPaths: string[], textContents?: (string | null)[]): void;
export declare function registerComponentFactory(name: string, factory: PrefabFactory): void;
/** @internal Associates a component constructor with its registered factory name. */
export declare function registerComponentClass(type: unknown, name: string): void;
/** @internal Caches one authored node transform before callbacks run. */
export declare function setScriptNodeTransform(reference: number, x: number, y: number): void;
/** @internal Caches one authored spatial transform stream before callbacks run. */
export declare function setScriptNodeTransform3D(reference: number, field: "position" | "rotation" | "scale", value: [number, number, number]): void;
/** @internal Caches one authored node scale and rotation. */
export declare function setScriptNodeScaleRotation(reference: number, x: number, y: number, angle: number): void;
/** @internal Resets scene-local handles before a scene's bindings load. */
export declare function resetScriptScene(): void;
export declare function registerRuntimeComponent(binding: number, owner: number, factory: number): Component;
export declare function registerScriptPrefab(asset: number, names: string[], build: PrefabBuilder, componentNames: string[], textContents?: (string | null)[]): void;
export declare function registerPrefabNode(reference: number, root: number, asset: number, parent: number): void;
export declare function registerPrefabComponent(binding: number, root: number, asset: number, ordinal: number, owner: number): Component;
export declare function prefabComponent(binding: number): Component | null;
export declare function releasePrefabComponent(binding: number): void;
export declare function releasePrefabNode(reference: number): void;
export declare function updatePrefabParent(reference: number, parent: number): void;
export type EasingName = "linear" | "quadIn" | "quadOut" | "quadInOut" | "cubicIn" | "cubicOut" | "cubicInOut";
/** Channels a tween can drive. Omitting a channel leaves it unchanged. */
export interface TweenValues {
    x?: number;
    y?: number;
    position?: {
        x?: number;
        y?: number;
    };
    scaleX?: number;
    scaleY?: number;
    scale?: {
        x?: number;
        y?: number;
    };
    angle?: number;
}
/** A chainable node tween advanced once per simulation tick. */
export declare class Tween {
    private readonly target;
    private steps;
    private index;
    private stepElapsed;
    private remainingRepeats;
    private forever;
    private running;
    constructor(target: NodeRef);
    to(duration: number, values: TweenValues, options?: {
        easing?: EasingName;
    }): this;
    by(duration: number, values: TweenValues, options?: {
        easing?: EasingName;
    }): this;
    delay(seconds: number): this;
    call(callback: () => void): this;
    /** Repeats the whole sequence this many additional times. */
    repeat(times?: number): this;
    repeatForever(): this;
    start(): this;
    stop(): this;
    private restart;
    private apply;
    /** @internal Advances this tween. Returns false when it has finished. */
    _advance(dt: number): boolean;
}
/** A chainable tween for any numeric script property. */
export declare class ValueTween {
    private readonly get;
    private readonly set;
    private readonly steps;
    private index;
    private elapsed;
    private repeats;
    private forever;
    private running;
    constructor(get: () => number, set: (value: number) => void);
    to(value: number, duration: number, options?: {
        easing?: EasingName;
    }): this;
    by(delta: number, duration: number, options?: {
        easing?: EasingName;
    }): this;
    delay(seconds: number): this;
    call(callback: () => void): this;
    repeat(times?: number): this;
    repeatForever(): this;
    start(): this;
    stop(): this;
    /** @internal Advances this value tween once per simulation tick. */
    _advance(dt: number): boolean;
    private resetSteps;
    private apply;
}
/** Creates a tween for any numeric property with a getter and setter. */
export declare function tweenValue(get: () => number, set: (value: number) => void): ValueTween;
/** High-level pointer gesture delivered by a GestureDetector. */
export declare class GestureEvent {
    readonly type: string;
    readonly x: number;
    readonly y: number;
    readonly deltaX: number;
    readonly deltaY: number;
    readonly direction: string;
    constructor(type: string, x: number, y: number, deltaX?: number, deltaY?: number, direction?: string);
}
interface GestureOptions {
    /** Node-local pixel movement that starts a pan or cancels a tap. */
    tapDistance?: number;
    /** Held seconds before a long press fires. */
    longPressSeconds?: number;
    /** Minimum node-local travel for a swipe on release. */
    swipeDistance?: number;
}
/** Recognises tap, double tap, long press, pan and swipe on one node. */
export declare class GestureDetector {
    private readonly node;
    private readonly listeners;
    private pointer;
    private startX;
    private startY;
    private lastX;
    private lastY;
    private held;
    private moved;
    private longPressed;
    private lastTap;
    private clock;
    private readonly tapDistance;
    private readonly longPressSeconds;
    private readonly swipeDistance;
    constructor(node: NodeRef, options?: GestureOptions);
    on(type: string, callback: (event: GestureEvent) => void): void;
    private emit;
    private readonly onStart;
    private readonly onMove;
    private readonly onEnd;
    private readonly onCancel;
    /** @internal Advances gesture timers once per simulation tick. */
    _advance(dt: number): void;
    destroy(): void;
}
/** @internal Advances every active gesture detector once per simulation tick. */
export declare function advanceGestures(dt: number): void;
/** @internal Drops gesture listeners before a new scene loads. */
export declare function resetGestures(): void;
/** Creates a node tween for a script or component node. */
export declare function tween(target: NodeRef | Node): Tween;
/** @internal Advances every active tween once per simulation tick. */
export declare function advanceTweens(dt: number): void;
export declare function executionOrder(_order: number): ClassDecorator;
type PropertyToken = NumberConstructor | typeof Integer | BooleanConstructor | StringConstructor | typeof Text | typeof Vector2 | typeof Vector3 | typeof Size | typeof Rect | typeof Color | typeof Bitmask | typeof Image | typeof TextRef | typeof ImageRef | typeof DesignRef | typeof NodeRef | typeof Prefab | typeof AudioClip | typeof SpriteFrame;
type PropertyOptions = {
    type?: PropertyToken;
    tooltip?: string;
    enum?: readonly string[];
    readonly?: boolean;
    min?: number;
    max?: number;
    step?: number;
    group?: string;
    slider?: boolean;
};
export declare function ccclass(target: Function): void;
export declare function ccclass(name?: string): ClassDecorator;
export declare function property(target: object, key: string | symbol): void;
export declare function property(options?: PropertyToken | PropertyOptions): PropertyDecorator;
