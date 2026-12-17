/* @ts-self-types="./shutoko_rs.d.ts" */

export class CarAssets {
    static __wrap(ptr) {
        const obj = Object.create(CarAssets.prototype);
        obj.__wbg_ptr = ptr;
        CarAssetsFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        CarAssetsFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_carassets_free(ptr, 0);
    }
    /**
     * @param {string} id
     * @returns {Promise<CarAssets>}
     */
    static fetch(id) {
        const ptr0 = passStringToWasm0(id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.carassets_fetch(ptr0, len0);
        return ret;
    }
    /**
     * @returns {CarParsed}
     */
    parse() {
        const ret = wasm.carassets_parse(this.__wbg_ptr);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        return CarParsed.__wrap(ret[0]);
    }
    /**
     * @returns {DriverParsed}
     */
    parse_driver() {
        const ret = wasm.carassets_parse_driver(this.__wbg_ptr);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        return DriverParsed.__wrap(ret[0]);
    }
    /**
     * Seçili kaplamanın doku değişimleri (stem -> url) JSON.
     * @param {string | null} [skin_id]
     * @returns {string}
     */
    skin_overrides(skin_id) {
        let deferred2_0;
        let deferred2_1;
        try {
            var ptr0 = isLikeNone(skin_id) ? 0 : passStringToWasm0(skin_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            var len0 = WASM_VECTOR_LEN;
            const ret = wasm.carassets_skin_overrides(this.__wbg_ptr, ptr0, len0);
            deferred2_0 = ret[0];
            deferred2_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
}
if (Symbol.dispose) CarAssets.prototype[Symbol.dispose] = CarAssets.prototype.free;

export class CarBuild {
    static __wrap(ptr) {
        const obj = Object.create(CarBuild.prototype);
        obj.__wbg_ptr = ptr;
        CarBuildFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        CarBuildFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_carbuild_free(ptr, 0);
    }
    /**
     * @returns {string}
     */
    meta_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.carbuild_meta_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
}
if (Symbol.dispose) CarBuild.prototype[Symbol.dispose] = CarBuild.prototype.free;

export class CarParsed {
    static __wrap(ptr) {
        const obj = Object.create(CarParsed.prototype);
        obj.__wbg_ptr = ptr;
        CarParsedFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        CarParsedFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_carparsed_free(ptr, 0);
    }
    /**
     * @param {number} i
     * @returns {Uint8Array}
     */
    image_bytes(i) {
        const ret = wasm.carparsed_image_bytes(this.__wbg_ptr, i);
        var v1 = getArrayU8FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
        return v1;
    }
    /**
     * Kullanılan görüntülerin (index, ad, mime, srgb/linear) listesi.
     * @returns {string}
     */
    images_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.carparsed_images_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
}
if (Symbol.dispose) CarParsed.prototype[Symbol.dispose] = CarParsed.prototype.free;

export class DriverParsed {
    static __wrap(ptr) {
        const obj = Object.create(DriverParsed.prototype);
        obj.__wbg_ptr = ptr;
        DriverParsedFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        DriverParsedFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_driverparsed_free(ptr, 0);
    }
    /**
     * @param {number} i
     * @returns {Uint8Array}
     */
    image_bytes(i) {
        const ret = wasm.driverparsed_image_bytes(this.__wbg_ptr, i);
        var v1 = getArrayU8FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
        return v1;
    }
    /**
     * @returns {string}
     */
    images_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.driverparsed_images_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
}
if (Symbol.dispose) DriverParsed.prototype[Symbol.dispose] = DriverParsed.prototype.free;

export class Engine {
    static __wrap(ptr) {
        const obj = Object.create(Engine.prototype);
        obj.__wbg_ptr = ptr;
        EngineFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        EngineFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_engine_free(ptr, 0);
    }
    /**
     * `environment_flat` düzeni: [amount, zoneIndex, kind, width, length, height, ...12 reverb].
     * @param {number} x
     * @param {number} y
     * @param {number} z
     * @returns {Float64Array}
     */
    acoustic_environment(x, y, z) {
        const ret = wasm.engine_acoustic_environment(this.__wbg_ptr, x, y, z);
        var v1 = getArrayF64FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 8, 8);
        return v1;
    }
    /**
     * @param {string} json
     */
    add_car_material(json) {
        const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_add_car_material(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {number} material_id
     * @param {number} part_group
     * @param {Uint8Array | number[]} vertex_bytes
     * @param {Uint8Array | number[]} index_bytes
     * @param {boolean} cockpit_hidden
     */
    add_car_mesh(material_id, part_group, vertex_bytes, index_bytes, cockpit_hidden) {
        const val3 = +material_id;
        const val4 = +part_group;
        const val5 = +cockpit_hidden;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passArray8ToWasm0(vertex_bytes, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArray8ToWasm0(index_bytes, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        wasm.engine_add_car_mesh(this.__wbg_ptr, val3, val4, ptr0, len0, ptr1, len1, val5);
    }
    /**
     * @param {number} tile_id
     * @param {Float32Array | number[]} vertices
     * @param {Uint32Array | number[]} indices
     * @param {number} category
     */
    add_collision_group(tile_id, vertices, indices, category) {
        const val3 = +tile_id;
        const val4 = +category;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passArrayF32ToWasm0(vertices, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArray32ToWasm0(indices, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 4, 4); }
            throw e;
        }
        const ret = wasm.engine_add_collision_group(this.__wbg_ptr, val3, ptr0, len0, ptr1, len1, val4);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {number} material_id
     * @param {Uint8Array | number[]} vertex_bytes
     * @param {Uint8Array | number[]} index_bytes
     */
    add_driver_mesh(material_id, vertex_bytes, index_bytes) {
        const val3 = +material_id;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passArray8ToWasm0(vertex_bytes, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArray8ToWasm0(index_bytes, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        wasm.engine_add_driver_mesh(this.__wbg_ptr, val3, ptr0, len0, ptr1, len1);
    }
    /**
     * @param {string} id
     * @param {Float32Array | number[]} bounds
     * @param {Uint8Array | number[]} vertex_bytes
     * @param {Uint8Array | number[]} index_bytes
     * @param {string} groups_json
     */
    add_render_tile(id, bounds, vertex_bytes, index_bytes, groups_json) {
        let ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3, ptr4, len4;
        try {
            ptr0 = passStringToWasm0(id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArrayF32ToWasm0(bounds, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passArray8ToWasm0(vertex_bytes, wasm.__wbindgen_malloc);
            len2 = WASM_VECTOR_LEN;
            ptr3 = passArray8ToWasm0(index_bytes, wasm.__wbindgen_malloc);
            len3 = WASM_VECTOR_LEN;
            ptr4 = passStringToWasm0(groups_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len4 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr4) { wasm.__wbindgen_free(ptr4, len4 * 1, 1); }
            if (ptr3) { wasm.__wbindgen_free(ptr3, len3 * 1, 1); }
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.engine_add_render_tile(this.__wbg_ptr, ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3, ptr4, len4);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {number} model_idx
     * @param {number} r
     * @param {number} g
     * @param {number} b
     * @param {number} roughness
     * @param {boolean} is_paint
     * @param {boolean} is_glass
     * @param {boolean} is_brake
     * @param {number} lamp_kind
     * @param {number} texture_index
     * @param {Uint8Array | number[]} vertex_bytes
     * @param {Uint8Array | number[]} index_bytes
     * @param {number} detail_index
     * @param {number} detail_amount
     * @param {number} detail_repeat
     */
    add_traffic_batch(model_idx, r, g, b, roughness, is_paint, is_glass, is_brake, lamp_kind, texture_index, vertex_bytes, index_bytes, detail_index, detail_amount, detail_repeat) {
        const val3 = +model_idx;
        const val4 = +r;
        const val5 = +g;
        const val6 = +b;
        const val7 = +roughness;
        const val8 = +is_paint;
        const val9 = +is_glass;
        const val10 = +is_brake;
        const val11 = +lamp_kind;
        const val12 = +texture_index;
        const val13 = +detail_index;
        const val14 = +detail_amount;
        const val15 = +detail_repeat;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passArray8ToWasm0(vertex_bytes, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArray8ToWasm0(index_bytes, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        wasm.engine_add_traffic_batch(this.__wbg_ptr, val3, val4, val5, val6, val7, val8, val9, val10, val11, val12, ptr0, len0, ptr1, len1, val13, val14, val15);
    }
    /**
     * @param {number} model_idx
     * @param {number} width
     * @param {number} height
     * @param {number} mip_count
     * @param {boolean} bc7
     * @param {Uint8Array | number[]} bytes
     * @returns {number}
     */
    add_traffic_detail_texture(model_idx, width, height, mip_count, bc7, bytes) {
        const val2 = +model_idx;
        const val3 = +width;
        const val4 = +height;
        const val5 = +mip_count;
        const val6 = +bc7;
        const ptr0 = passArray8ToWasm0(bytes, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_add_traffic_detail_texture(this.__wbg_ptr, val2, val3, val4, val5, val6, ptr0, len0);
        return ret;
    }
    /**
     * @param {number} model_idx
     * @param {number} width
     * @param {number} height
     * @param {number} mip_count
     * @param {boolean} bc7
     * @param {Uint8Array | number[]} bytes
     * @returns {number}
     */
    add_traffic_texture(model_idx, width, height, mip_count, bc7, bytes) {
        const val2 = +model_idx;
        const val3 = +width;
        const val4 = +height;
        const val5 = +mip_count;
        const val6 = +bc7;
        const ptr0 = passArray8ToWasm0(bytes, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_add_traffic_texture(this.__wbg_ptr, val2, val3, val4, val5, val6, ptr0, len0);
        return ret;
    }
    /**
     * Direksiyon LED halo geometrisi (referans wheel-lights.js); malzeme: halo atlas dokulu add_car_material.
     * @param {number} led
     * @param {number} material_id
     * @param {Uint8Array | number[]} vertices
     */
    add_wheel_halo(led, material_id, vertices) {
        const val2 = +led;
        const val3 = +material_id;
        const ptr0 = passArray8ToWasm0(vertices, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_add_wheel_halo(this.__wbg_ptr, val2, val3, ptr0, len0);
    }
    /**
     * drive-physics.js: kol yolundayken kare başına çağrılır (değişince değil).
     * @param {number} return_speed
     * @param {number} reversal_speed
     * @param {number} force
     * @param {number} damping
     * @param {number} feedback
     * @param {number} feedback_same
     * @param {number} feedback_opposite
     * @param {number} feedback_gamma
     */
    apply_gamepad_race_tuning(return_speed, reversal_speed, force, damping, feedback, feedback_same, feedback_opposite, feedback_gamma) {
        wasm.engine_apply_gamepad_race_tuning(this.__wbg_ptr, return_speed, reversal_speed, force, damping, feedback, feedback_same, feedback_opposite, feedback_gamma);
    }
    /**
     * @param {number} slot
     * @param {number} spawn_gen
     * @param {number} closing
     * @param {number} hit_x
     * @param {number} hit_y
     * @param {number} hit_z
     * @param {number} nx
     * @param {number} nz
     */
    apply_remote_traffic_hit(slot, spawn_gen, closing, hit_x, hit_y, hit_z, nx, nz) {
        wasm.engine_apply_remote_traffic_hit(this.__wbg_ptr, slot, spawn_gen, closing, hit_x, hit_y, hit_z, nx, nz);
    }
    /**
     * drive-physics.js takeAudioFrame: [grip×4, 3×(var, closing, scrape, x, y, z)] — temas konumu araç yerelinde.
     * Temas verisi okunur okunmaz temizlenir (3 ms'lik çarpma kare arasında kaybolmaz).
     * Aktif temas aynı karede sarsıntı tepmesini de kurar (road-audio.js
     * `ContactAudio.update` darbe eşiği `closing >= 2/3.6` m/s → 1.0,
     * altında kalan sürtme bordür kuralı → 0.15); `update_instruments` tüketir.
     * @returns {Float32Array}
     */
    audio_frame() {
        const ret = wasm.engine_audio_frame(this.__wbg_ptr);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * scene.js audioView(): FMOD dinleyicisi araba yerel uzayında + 200 ms'de bir rüzgâr/tekerlek tıkanıklığı.
     * Düzen: [pos(3), forward(3), up(3), occWind, occWheel, ...environment_flat(18)].
     * @param {number} now_ms
     * @returns {Float64Array}
     */
    audio_spatial(now_ms) {
        const ret = wasm.engine_audio_spatial(this.__wbg_ptr, now_ms);
        var v1 = getArrayF64FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 8, 8);
        return v1;
    }
    /**
     * @param {string} id
     * @param {number} mass
     * @param {number} max_speed
     * @param {number} dynamic
     * @param {Float32Array | number[]} vertices
     * @param {Float32Array | number[]} indices
     * @param {boolean} vintage
     * @returns {number}
     */
    begin_traffic_model(id, mass, max_speed, dynamic, vertices, indices, vintage) {
        const val4 = +mass;
        const val5 = +max_speed;
        const val6 = +dynamic;
        const val7 = +vintage;
        let ptr0, len0, ptr1, len1, ptr2, len2;
        try {
            ptr0 = passStringToWasm0(id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArrayF32ToWasm0(vertices, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passArrayF32ToWasm0(indices, wasm.__wbindgen_malloc);
            len2 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 4, 4); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.engine_begin_traffic_model(this.__wbg_ptr, ptr0, len0, val4, val5, val6, ptr1, len1, ptr2, len2, val7);
        return ret >>> 0;
    }
    /**
     * `loadR35Car` (JS) karşılığı: tüm malzeme/mesh/bağlantı çağrılarını yapar; görüntü ve tuval işleri için özet döner.
     * @param {CarAssets} assets
     * @param {CarParsed} parsed
     * @param {string | null} [skin_id]
     * @returns {CarBuild}
     */
    build_car(assets, parsed, skin_id) {
        _assertClass(assets, CarAssets);
        _assertClass(parsed, CarParsed);
        var ptr0 = isLikeNone(skin_id) ? 0 : passStringToWasm0(skin_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        var len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_build_car(this.__wbg_ptr, assets.__wbg_ptr, parsed.__wbg_ptr, ptr0, len0);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        return CarBuild.__wrap(ret[0]);
    }
    /**
     * `loadR35Driver` karşılığı; JSON { joints, meshes } döner.
     * @param {CarAssets} assets
     * @param {DriverParsed} parsed
     * @returns {string}
     */
    build_driver(assets, parsed) {
        let deferred2_0;
        let deferred2_1;
        try {
            _assertClass(assets, CarAssets);
            _assertClass(parsed, DriverParsed);
            const ret = wasm.engine_build_driver(this.__wbg_ptr, assets.__wbg_ptr, parsed.__wbg_ptr);
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    /**
     * Build per-material bind groups for a remote skin (call after all
     * `upload_remote_skin_rgba` calls for that skin).
     * @param {string} skin_id
     */
    build_remote_skin(skin_id) {
        const ptr0 = passStringToWasm0(skin_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_build_remote_skin(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * cabin-lighting.js: dört cam düğümünün (araç-kök uzayı) üçgen ağını ekle; cabin_build ile kurulur.
     * @param {Float64Array | number[]} positions
     * @param {Uint32Array | number[]} indices
     */
    cabin_add_window(positions, indices) {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passArrayF64ToWasm0(positions, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArray32ToWasm0(indices, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 8, 8); }
            throw e;
        }
        wasm.engine_cabin_add_window(this.__wbg_ptr, ptr0, len0, ptr1, len1);
    }
    /**
     * createR35CabinLighting: 6 cam bileşeni bulunursa GPU kaynaklarını yazar (false = kabin aydınlatması yok).
     * @returns {boolean}
     */
    cabin_build() {
        const ret = wasm.engine_cabin_build(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * @returns {string}
     */
    cabin_info() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_cabin_info(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * @returns {Float32Array}
     */
    camera_state() {
        const ret = wasm.engine_camera_state(this.__wbg_ptr);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * @returns {Float32Array}
     */
    car_matrix() {
        const ret = wasm.engine_car_matrix(this.__wbg_ptr);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    clear_car() {
        wasm.engine_clear_car(this.__wbg_ptr);
    }
    clear_controls() {
        wasm.engine_clear_controls(this.__wbg_ptr);
    }
    /**
     * @param {boolean} enabled
     * @param {number} count
     * @param {number} pace
     * @param {number} aggression
     */
    configure_traffic(enabled, count, pace, aggression) {
        wasm.engine_configure_traffic(this.__wbg_ptr, enabled, count, pace, aggression);
    }
    /**
     * @param {string} code
     * @param {boolean} down
     */
    control_event(code, down) {
        const val2 = +down;
        const ptr0 = passStringToWasm0(code, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_control_event(this.__wbg_ptr, ptr0, len0, val2);
    }
    /**
     * `internal_w/h`: iç render boyutu. Referans 1920x1080 (FIXED_RENDER_SIZE); daha büyüğü FSR'dan önce daha çok piksel çizer.
     * @param {HTMLCanvasElement} canvas
     * @param {number} internal_w
     * @param {number} internal_h
     * @param {Int32Array | number[]} grid_meta
     * @param {Float32Array | number[]} grid_data
     * @returns {Promise<Engine>}
     */
    static create(canvas, internal_w, internal_h, grid_meta, grid_data) {
        const val3 = +internal_w;
        const val4 = +internal_h;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passArray32ToWasm0(grid_meta, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArrayF32ToWasm0(grid_data, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 4, 4); }
            throw e;
        }
        const ret = wasm.engine_create(canvas, val3, val4, ptr0, len0, ptr1, len1);
        return ret;
    }
    /**
     * @param {boolean} exterior
     * @returns {number}
     */
    cycle_camera(exterior) {
        const ret = wasm.engine_cycle_camera(this.__wbg_ptr, exterior);
        return ret;
    }
    /**
     * @returns {number}
     */
    cycle_headlights() {
        const ret = wasm.engine_cycle_headlights(this.__wbg_ptr);
        return ret;
    }
    /**
     * Hata ayıklama: çizilen trafik araçlarının yol yan eğimi (instance matrisinin sağ ekseninin y bileşeni).
     * @returns {string}
     */
    debug_traffic_roll() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_debug_traffic_roll(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * On-demand traffic diagnostics for browser integration checks.
     * @returns {string}
     */
    debug_traffic_state() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_debug_traffic_state(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * @param {number} tile
     */
    drop_collision_tile(tile) {
        wasm.engine_drop_collision_tile(this.__wbg_ptr, tile);
    }
    /**
     * @param {string} path
     * @param {boolean} srgb
     */
    drop_map_texture(path, srgb) {
        const val2 = +srgb;
        const ptr0 = passStringToWasm0(path, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_drop_map_texture(this.__wbg_ptr, ptr0, len0, val2);
    }
    /**
     * @param {string} id
     */
    drop_render_tile(id) {
        const ptr0 = passStringToWasm0(id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_drop_render_tile(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * @param {number} tracking
     * @param {number} force
     */
    enable_script_neck(tracking, force) {
        wasm.engine_enable_script_neck(this.__wbg_ptr, tracking, force);
    }
    /**
     * @returns {Float32Array}
     */
    export_traffic_snapshot() {
        const ret = wasm.engine_export_traffic_snapshot(this.__wbg_ptr);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * [exposure, maximumExposure, staticMix, yebis, cbe, aeMax, screenAvg, hasScreen, cubeAvg, lo, hi, hasCube, ...]
     * @returns {Float32Array}
     */
    exposure_debug() {
        const ret = wasm.engine_exposure_debug(this.__wbg_ptr);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * drive-physics.js setScriptFrame: CSP betiği kare süresini her kare ister.
     * @param {number} dt
     */
    gamepad_script_dt(dt) {
        wasm.engine_gamepad_script_dt(this.__wbg_ptr, dt);
    }
    /**
     * Tüketici durumu (tanı): kapı + yüklenen pane sayısı. Piksel iddiası yok.
     * @returns {string}
     */
    glass_consumer_status() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_glass_consumer_status(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Bağlı su/iz/final çerçevesi (tanı): `Renderer::glass_frame_status`
     * çıktısı — gölge başlığı + `bound` + `probeReady`. Piksel iddiası yok.
     * @returns {string}
     */
    glass_frame_status() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_glass_frame_status(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Cam girdi/kapı durumu (tanı, saf veri): gerçek pane çerçeveleri +
     * gerçek ıslaklık (`weather_fx[1]`) + gerçek pencere açıklığı ile
     * `glass_rain::pane_overlay_visible` kapısı her yuva için çalışır;
     * silecek açısı `glass_rain::wiper_angle` ile gerçek fazdan gelir.
     * Silecek dilim uçları `car_loader::WiperBlade` ile bağlıdır (gerçek
     * SUB1 bbox uçları + dinlenme mesh dünyası): animasyonlu uç
     * `wipers[side].delta(faz) * mesh_world * local` ile bulunur, ön pane
     * `glass_rain::project_blade_uv` ile izdüşer. Klip/pane eksikse
     * `bladesBound=false` raporlanır, park pozu gösterilir, uydurma dilim yok.
     * Önceki/şimdiki dilim geçmişi (`glass-water.js` `lastBlade` anlık
     * görüntüsü) sim kadansında tutulur: ilk bağda `previous = current`
     * (süpürme yok), klip yoksa dinlenme pozu izdüşer (hâlâ `old == cur`,
     * süpürme yok). Pane ataleti gerçek hız farkından gelir
     * (`glass-rain.js` `lastSpeed` izi + `lateralAcceleration`): ilk karede
     * boyuna ivme 0, geçersiz `dt`/hızda durum değişmez. Piksel iddiası yok.
     * @returns {string}
     */
    glass_inputs_status() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_glass_inputs_status(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Proxy optik geçidi (tanı): kapı + indis + eksik girdiler. Piksel iddiası yok.
     * @returns {string}
     */
    glass_optics_status() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_glass_optics_status(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * @returns {number}
     */
    glass_rain_pane_count() {
        const ret = wasm.engine_glass_rain_pane_count(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Bir panenin 128² kaplama maskesi (satır-öncelikli). Yoksa boş döner.
     * @param {number} index
     * @returns {Float32Array}
     */
    glass_rain_pane_mask(index) {
        const ret = wasm.engine_glass_rain_pane_mask(this.__wbg_ptr, index);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * Bir panenin `TANGENT.xy` geçişi (düz `[x0,y0,...]`).
     * @param {number} index
     * @returns {Float32Array}
     */
    glass_rain_pane_native_uv(index) {
        const ret = wasm.engine_glass_rain_pane_native_uv(this.__wbg_ptr, index);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * Bir panenin sınırlayıcı-kutu UV'si (`ids` sırasıyla, düz `[u0,v0,...]`).
     * @param {number} index
     * @returns {Float32Array}
     */
    glass_rain_pane_uv(index) {
        const ret = wasm.engine_glass_rain_pane_uv(this.__wbg_ptr, index);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * Altı pane özeti (tüketici: yağmur/GPU paketi). Sıra `glass-rain.js` ile aynı:
     * front, rear_sides bileşenleri, driver, passenger. Maske/UV hamlesi ayrı
     * erişimcilerde; bu JSON yalnız çerçeve + kaynak bilgisidir.
     * @returns {string}
     */
    glass_rain_panes_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_glass_rain_panes_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Renderer tüketici çerçevesi (tanı/sözleşme, saf veri): `glass-water.js`
     * `GlassWater.update` yazım sırasının Rust karşılığı — 3 dilim + 3 eski
     * dilim (pane UV, parkta `-2`) ve 6 pane ataleti (pane düzlemi, ±25).
     * Aynı çerçeve her kadans adımında `step_windscreen` içinden tipli
     * arayüzle tampona yazılır (`Renderer::set_glass_water_frame` /
     * `set_glass_trace_blades` / `set_glass_final_blades`); kapı kapalı
     * olduğu için dispatch yok, tampon/gölge gerçektir. Piksel iddiası yok.
     * @returns {string}
     */
    glass_water_frame_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_glass_water_frame_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * @param {boolean} on
     */
    gpu_profile(on) {
        wasm.engine_gpu_profile(this.__wbg_ptr, on);
    }
    /**
     * @returns {string}
     */
    gpu_profile_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_gpu_profile_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Yoğunluk >0.001 olunca hacim gürültüsünün (smoke3D.r8) yüklenmesi gerekir.
     * @returns {boolean}
     */
    ground_fog_wants_volume() {
        const ret = wasm.engine_ground_fog_wants_volume(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * @returns {boolean}
     */
    has_bc_compression() {
        const ret = wasm.engine_has_bc_compression(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * True once `build_remote_skin(skin_id)` has finished binding that
     * skin's material overrides (düz-boya yedeği dahil). Yükleme sürerken
     * false kalır; o aralıkta uzak araç düz boyayla çizilir.
     * @param {string} skin_id
     * @returns {boolean}
     */
    has_remote_skin(skin_id) {
        const ptr0 = passStringToWasm0(skin_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_has_remote_skin(this.__wbg_ptr, ptr0, len0);
        return ret !== 0;
    }
    /**
     * @returns {boolean}
     */
    horn_pressed() {
        const ret = wasm.engine_horn_pressed(this.__wbg_ptr);
        return ret !== 0;
    }
    init_drive() {
        const ret = wasm.engine_init_drive(this.__wbg_ptr);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * [kapalılık(0..1), bakış görünürlüğü, araç yerel x, y, z] — world-environment.js roofTarget girdileri.
     * [kamera konumu xyz, bakış yönü xyz] (araç merkezli sahne koordinatı; Three kamerasının dünya konumu/yönü).
     * ground-fog.js: fast_lane.ai + manifest.anchor'dan billboard sis alanını kurar.
     * @param {Uint8Array | number[]} ai_bytes
     * @param {number} ax
     * @param {number} ay
     * @param {number} az
     * @returns {number}
     */
    init_ground_fog(ai_bytes, ax, ay, az) {
        const val2 = +ax;
        const val3 = +ay;
        const val4 = +az;
        const ptr0 = passArray8ToWasm0(ai_bytes, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_init_ground_fog(this.__wbg_ptr, ptr0, len0, val2, val3, val4);
        return ret >>> 0;
    }
    /**
     * @param {number} index
     * @returns {string}
     */
    instrument_text(index) {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_instrument_text(this.__wbg_ptr, index);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    invalidate_instruments() {
        wasm.engine_invalidate_instruments(this.__wbg_ptr);
    }
    /**
     * csp-lightning.js strike(direction, color): yön.y >= .4 ise çizilmez.
     * @param {number} dx
     * @param {number} dy
     * @param {number} dz
     * @param {number} r
     * @param {number} g
     * @param {number} b
     */
    lightning_strike(dx, dy, dz, r, g, b) {
        wasm.engine_lightning_strike(this.__wbg_ptr, dx, dy, dz, r, g, b);
    }
    /**
     * @param {Uint8Array | number[]} bytes
     */
    load_car_pack(bytes) {
        const ptr0 = passArray8ToWasm0(bytes, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_load_car_pack(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {string} json
     * @returns {number}
     */
    load_driver_rig(json) {
        const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_load_driver_rig(this.__wbg_ptr, ptr0, len0);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        return ret[0] >>> 0;
    }
    /**
     * @param {string} json
     * @param {string | null} [spawn_name]
     * @returns {string}
     */
    load_manifest(json, spawn_name) {
        let deferred4_0;
        let deferred4_1;
        try {
            let ptr0, len0, ptr1, len1;
            try {
                ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
                len0 = WASM_VECTOR_LEN;
                ptr1 = isLikeNone(spawn_name) ? 0 : passStringToWasm0(spawn_name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
                len1 = WASM_VECTOR_LEN;
            } catch (e) {
                if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
                if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
                throw e;
            }
            const ret = wasm.engine_load_manifest(this.__wbg_ptr, ptr0, len0, ptr1, len1);
            var ptr3 = ret[0];
            var len3 = ret[1];
            if (ret[3]) {
                ptr3 = 0; len3 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred4_0 = ptr3;
            deferred4_1 = len3;
            return getStringFromWasm0(ptr3, len3);
        } finally {
            wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
        }
    }
    /**
     * @param {string} json
     * @param {string} routes
     * @returns {string}
     */
    load_traffic_roads(json, routes) {
        let deferred4_0;
        let deferred4_1;
        try {
            let ptr0, len0, ptr1, len1;
            try {
                ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
                len0 = WASM_VECTOR_LEN;
                ptr1 = passStringToWasm0(routes, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
                len1 = WASM_VECTOR_LEN;
            } catch (e) {
                if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
                if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
                throw e;
            }
            const ret = wasm.engine_load_traffic_roads(this.__wbg_ptr, ptr0, len0, ptr1, len1);
            var ptr3 = ret[0];
            var len3 = ret[1];
            if (ret[3]) {
                ptr3 = 0; len3 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred4_0 = ptr3;
            deferred4_1 = len3;
            return getStringFromWasm0(ptr3, len3);
        } finally {
            wasm.__wbindgen_free(deferred4_0, deferred4_1, 1);
        }
    }
    /**
     * @param {number} x
     * @param {number} y
     * @param {number} z
     * @returns {number}
     */
    map_ground_height(x, y, z) {
        const ret = wasm.engine_map_ground_height(this.__wbg_ptr, x, y, z);
        return ret;
    }
    /**
     * Referanstaki CanvasTexture+LinearFilter okumaları (sayaç yazıları, Pioneer): mip ve anisotropi yok.
     * @param {number} id
     */
    mark_car_display_texture(id) {
        wasm.engine_mark_car_display_texture(this.__wbg_ptr, id);
    }
    /**
     * @param {number} id
     */
    mark_car_local_skin_override(id) {
        wasm.engine_mark_car_local_skin_override(this.__wbg_ptr, id);
    }
    /**
     * @param {number} dt
     * @param {boolean} collision_ready
     * @returns {boolean}
     */
    needs_recovery(dt, collision_ready) {
        const ret = wasm.engine_needs_recovery(this.__wbg_ptr, dt, collision_ready);
        return ret !== 0;
    }
    /**
     * @param {Uint32Array | number[]} tiles
     */
    publish_collision_tiles(tiles) {
        const ptr0 = passArray32ToWasm0(tiles, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_publish_collision_tiles(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * Tanı: bu karedeki çizilen rain3d damla sayısı.
     * @returns {number}
     */
    rain3d_count() {
        const ret = wasm.engine_rain3d_count(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @param {Float64Array} out
     */
    read_frame(out) {
        wasm.engine_read_frame(this.__wbg_ptr, out);
    }
    /**
     * Gamepad haptics girdisi (her kare, dokunmadan okunur):
     * [0] |hız| m/s, [1..5] tekerlek yükleri N, [5..9] süspansiyon yolu m,
     * [9..13] hub damper hızı m/s (+ kasis), [13..19] 3 temas kategorisi × (closing km/h, scrape m/s),
     * [19] gövde dikey ivmesi (g), [20] oyuncu↔trafik kapanma hızı km/h (backstop dahil),
     * [21] yan hız m/s, [22] dikey hız m/s, [23] ileri hız m/s (işaretli).
     * @param {Float32Array} out
     */
    read_haptics(out) {
        wasm.engine_read_haptics(this.__wbg_ptr, out);
    }
    /**
     * @param {Float64Array} out
     */
    read_pose(out) {
        wasm.engine_read_pose(this.__wbg_ptr, out);
    }
    reseed_traffic() {
        wasm.engine_reseed_traffic(this.__wbg_ptr);
    }
    /**
     * @param {number} width
     * @param {number} height
     */
    resize(width, height) {
        wasm.engine_resize(this.__wbg_ptr, width, height);
    }
    /**
     * @returns {Float32Array}
     */
    roof_probe() {
        const ret = wasm.engine_roof_probe(this.__wbg_ptr);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * Aracın sahne çerçevesindeki dünya matrisi (kolon-öncelikli 16 float); ses tıkanıklığı sondaları için.
     * acoustics.json içeriği (SFXSpace kutuları).
     * @param {string} json
     */
    set_acoustic_zones(json) {
        const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_set_acoustic_zones(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * vehicle.js `clutchAssist` karşılığı (web/main.js sahibine API).
     * @param {boolean} on
     */
    set_auto_clutch(on) {
        wasm.engine_set_auto_clutch(this.__wbg_ptr, on);
    }
    /**
     * @param {number} v
     */
    set_cabin_debug(v) {
        wasm.engine_set_cabin_debug(this.__wbg_ptr, v);
    }
    /**
     * Geçici tanı: 1 ise kabin lamba ızgarası baypas edilir (shader geri-dönüş yolu).
     * @param {number} v
     */
    set_cabin_grid_bypass(v) {
        wasm.engine_set_cabin_grid_bypass(this.__wbg_ptr, v);
    }
    /**
     * @param {number} mode
     */
    set_camera_mode(mode) {
        wasm.engine_set_camera_mode(this.__wbg_ptr, mode);
    }
    /**
     * @param {number} fov
     * @param {number} ox
     * @param {number} oy
     * @param {number} oz
     * @param {number} pitch_deg
     * @param {boolean} neck_on
     */
    set_camera_settings(fov, ox, oy, oz, pitch_deg, neck_on) {
        wasm.engine_set_camera_settings(this.__wbg_ptr, fov, ox, oy, oz, pitch_deg, neck_on);
    }
    /**
     * @param {number} yaw_deg
     */
    set_camera_yaw(yaw_deg) {
        wasm.engine_set_camera_yaw(this.__wbg_ptr, yaw_deg);
    }
    /**
     * scene.js carLightMesh durumu; `data` yalnız doku değişince (64×64×4 float). visible = hazır && yağmur > .02.
     * @param {boolean} visible
     * @param {number} yaw
     * @param {Float32Array | number[] | null} [data]
     */
    set_car_lightmap(visible, yaw, data) {
        const val2 = +visible;
        const val3 = +yaw;
        var ptr0 = isLikeNone(data) ? 0 : passArrayF32ToWasm0(data, wasm.__wbindgen_malloc);
        var len0 = WASM_VECTOR_LEN;
        wasm.engine_set_car_lightmap(this.__wbg_ptr, val2, val3, ptr0, len0);
    }
    /**
     * @param {Uint8Array | number[]} bytes
     */
    set_cloud_noise_dds(bytes) {
        const ptr0 = passArray8ToWasm0(bytes, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_set_cloud_noise_dds(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {number} count
     * @param {Float32Array | number[]} uniforms
     * @param {Float32Array | number[]} instances
     */
    set_clouds_v2(count, uniforms, instances) {
        const val3 = +count;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passArrayF32ToWasm0(uniforms, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArrayF32ToWasm0(instances, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 4, 4); }
            throw e;
        }
        wasm.engine_set_clouds_v2(this.__wbg_ptr, val3, ptr0, len0, ptr1, len1);
    }
    /**
     * @param {Uint8Array | number[]} atlas
     * @param {number} aw
     * @param {number} ah
     * @param {Uint8Array | number[]} noise
     * @param {number} nw
     * @param {number} nh
     * @param {number} nd
     */
    set_clouds_v2_assets(atlas, aw, ah, noise, nw, nh, nd) {
        const val3 = +aw;
        const val4 = +ah;
        const val5 = +nw;
        const val6 = +nh;
        const val7 = +nd;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passArray8ToWasm0(atlas, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArray8ToWasm0(noise, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.engine_set_clouds_v2_assets(this.__wbg_ptr, ptr0, len0, val3, val4, ptr1, len1, val5, val6, val7);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {boolean} player_collision
     * @param {boolean} traffic_collision
     */
    set_collision_flags(player_collision, traffic_collision) {
        wasm.engine_set_collision_flags(this.__wbg_ptr, player_collision, traffic_collision);
    }
    /**
     * `?dark=` yerel deneyi: gece gösterge kümesi görünümü (ibre parıltısı, beyaz LCD, kadran sızması). Bkz. Renderer::set_dark.
     * @param {boolean} on
     * @param {number} fill
     * @param {Float32Array | number[]} k
     */
    set_dark(on, fill, k) {
        const val2 = +on;
        const val3 = +fill;
        const ptr0 = passArrayF32ToWasm0(k, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_set_dark(this.__wbg_ptr, val2, val3, ptr0, len0);
    }
    /**
     * @param {number} mask
     */
    set_draw_mask(mask) {
        wasm.engine_set_draw_mask(this.__wbg_ptr, mask);
    }
    /**
     * @param {boolean} on
     */
    set_exposure_debug(on) {
        wasm.engine_set_exposure_debug(this.__wbg_ptr, on);
    }
    /**
     * @param {number} ambient
     * @param {number} up_visibility
     */
    set_exposure_env(ambient, up_visibility) {
        wasm.engine_set_exposure_env(this.__wbg_ptr, ambient, up_visibility);
    }
    /**
     * world-environment.js: HemisphereLight/Moonlight/Sunlight, her biri renk × şiddet (doğrusal RGB).
     * @param {number} r
     * @param {number} g
     * @param {number} b
     * @param {number} density
     */
    set_fog(r, g, b, density) {
        wasm.engine_set_fog(this.__wbg_ptr, r, g, b, density);
    }
    /**
     * Gerçek damla detayı (`/presets/csp/drops-detail.png` RGBA; `glass-refraction.js`
     * `NoColorSpace` karşılığı). Boyut tutmazsa `Err` (yer tutucu korunur).
     * @param {number} w
     * @param {number} h
     * @param {Uint8Array | number[]} rgba
     */
    set_glass_drop_detail(w, h, rgba) {
        const val2 = +w;
        const val3 = +h;
        const ptr0 = passArray8ToWasm0(rgba, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_set_glass_drop_detail(this.__wbg_ptr, val2, val3, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {Uint8Array | number[]} data
     */
    set_ground_fog_volume(data) {
        const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_set_ground_fog_volume(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * kinds: ground-fog.js `[pure.id, sourceProfile.id, name, weather]` adayları (virgülle).
     * @param {boolean} is_pure
     * @param {string} kinds
     * @param {number} humidity
     * @param {number} mist
     * @param {number} wind
     * @param {number} r
     * @param {number} g
     * @param {number} b
     */
    set_ground_fog_weather(is_pure, kinds, humidity, mist, wind, r, g, b) {
        const val2 = +is_pure;
        const val3 = +humidity;
        const val4 = +mist;
        const val5 = +wind;
        const val6 = +r;
        const val7 = +g;
        const val8 = +b;
        const ptr0 = passStringToWasm0(kinds, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_set_ground_fog_weather(this.__wbg_ptr, val2, ptr0, len0, val3, val4, val5, val6, val7, val8);
    }
    /**
     * @param {boolean} on
     */
    set_hazards(on) {
        wasm.engine_set_hazards(this.__wbg_ptr, on);
    }
    /**
     * @param {number} lx
     * @param {number} ly
     * @param {number} lz
     * @param {number} rx
     * @param {number} ry
     * @param {number} rz
     */
    set_headlight_anchors(lx, ly, lz, rx, ry, rz) {
        wasm.engine_set_headlight_anchors(this.__wbg_ptr, lx, ly, lz, rx, ry, rz);
    }
    /**
     * @param {number} mode
     */
    set_headlight_mode(mode) {
        wasm.engine_set_headlight_mode(this.__wbg_ptr, mode);
    }
    /**
     * Sağ tık / sağ çubukla etrafa bakma (radyan; referans `look`/`lookPitch`, pozitif yaw = sola).
     * @param {number} yaw
     * @param {number} pitch
     */
    set_look(yaw, pitch) {
        wasm.engine_set_look(this.__wbg_ptr, yaw, pitch);
    }
    /**
     * @param {number} idx
     * @param {number} x0
     * @param {number} y0
     * @param {number} z0
     * @param {number} x1
     * @param {number} y1
     * @param {number} z1
     */
    set_mirror_bounds(idx, x0, y0, z0, x1, y1, z1) {
        wasm.engine_set_mirror_bounds(this.__wbg_ptr, idx, x0, y0, z0, x1, y1, z1);
    }
    /**
     * @param {number} idx
     * @param {number} cx
     * @param {number} cy
     * @param {number} cz
     * @param {number} nx
     * @param {number} ny
     * @param {number} nz
     */
    set_mirror_geometry(idx, cx, cy, cz, nx, ny, nz) {
        wasm.engine_set_mirror_geometry(this.__wbg_ptr, idx, cx, cy, cz, nx, ny, nz);
    }
    /**
     * @param {number} mode
     */
    set_mp_traffic_mode(mode) {
        wasm.engine_set_mp_traffic_mode(this.__wbg_ptr, mode);
    }
    /**
     * @param {number} distance
     * @param {number} forward
     * @param {number} side
     * @param {number} x
     * @param {number} y
     * @param {number} z
     */
    set_neck_road(distance, forward, side, x, y, z) {
        wasm.engine_set_neck_road(this.__wbg_ptr, distance, forward, side, x, y, z);
    }
    /**
     * @param {number} kind
     * @param {number} x
     * @param {number} y
     * @param {number} z
     */
    set_needle_axis(kind, x, y, z) {
        wasm.engine_set_needle_axis(this.__wbg_ptr, kind, x, y, z);
    }
    /**
     * @param {number} kind
     * @param {number} x
     * @param {number} y
     * @param {number} z
     */
    set_needle_pivot(kind, x, y, z) {
        wasm.engine_set_needle_pivot(this.__wbg_ptr, kind, x, y, z);
    }
    /**
     * Deneysel `?opt=` maskesi -> `Renderer::set_opt_mask` -> `FrameUniform.dbg.y`.
     * `0` iken varsayılan render davranışı değişmez.
     * @param {number} mask
     */
    set_opt_mask(mask) {
        wasm.engine_set_opt_mask(this.__wbg_ptr, mask);
    }
    /**
     * @param {number} direction
     * @param {string} json
     */
    set_paddle_clip(direction, json) {
        const val2 = +direction;
        const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_set_paddle_clip(this.__wbg_ptr, val2, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {boolean} active
     */
    set_pioneer_music_active(active) {
        wasm.engine_set_pioneer_music_active(this.__wbg_ptr, active);
    }
    /**
     * Ölçüm anahtarı: FXAA ve FSR geçişlerini ayrı ayrı kapatır.
     * @param {boolean} fxaa
     * @param {boolean} fsr
     */
    set_post_debug(fxaa, fsr) {
        wasm.engine_set_post_debug(this.__wbg_ptr, fxaa, fsr);
    }
    /**
     * @param {Float32Array | number[]} values
     */
    set_post_profile(values) {
        const ptr0 = passArrayF32ToWasm0(values, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_set_post_profile(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * world-environment.js `rainStrength` (ham yağış, rain3d girdisi) ve csp-rain.js rainVelocity (rüzgâr).
     * @param {number} rain
     * @param {number} vx
     * @param {number} vz
     */
    set_rain3d_input(rain, vx, vz) {
        wasm.engine_set_rain3d_input(this.__wbg_ptr, rain, vx, vz);
    }
    /**
     * rain-haze.js ayarları: [yoğunluk, mesafe katsayısı, rüzgâr x, y, z].
     * @param {number} intensity
     * @param {number} distance
     * @param {number} wind_x
     * @param {number} wind_y
     * @param {number} wind_z
     */
    set_rain_haze(intensity, distance, wind_x, wind_y, wind_z) {
        wasm.engine_set_rain_haze(this.__wbg_ptr, intensity, distance, wind_x, wind_y, wind_z);
    }
    /**
     * @param {Uint8Array | number[]} bytes
     */
    set_rain_haze_noise(bytes) {
        const ptr0 = passArray8ToWasm0(bytes, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_set_rain_haze_noise(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * Assign an exact skin to a remote player (`peer_id` = chunk[13] as u32).
     * Empty `skin_id` clears back to the default shared textures.
     * @param {number} peer_id
     * @param {string} skin_id
     */
    set_remote_player_skin(peer_id, skin_id) {
        const val2 = +peer_id;
        const ptr0 = passStringToWasm0(skin_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_set_remote_player_skin(this.__wbg_ptr, val2, ptr0, len0);
    }
    /**
     * Multiplayer remote players: 14 floats per player
     * `[x, y, z, yaw, speed, brake, steer, pitch, roll, r, g, b, flags_f32, peer_id_f32]`
     * where `flags = flags_f32 as u32`: `headlight_mode = flags & 3` (0=off,1=low,2=high),
     * `reverse = flags & 4 != 0`, `sig_left = flags & 8 != 0`, `sig_right = flags & 16 != 0`,
     * `hazards = flags & 32 != 0`.
     * @param {Float32Array | number[]} data
     */
    set_remote_players(data) {
        const ptr0 = passArrayF32ToWasm0(data, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_set_remote_players(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * road-water.js update(dt, {wet, water}): yol su deposu ve saati.
     * @param {number} wet
     * @param {number} water
     * @param {number} dt
     */
    set_road_water(wet, water, dt) {
        wasm.engine_set_road_water(this.__wbg_ptr, wet, water, dt);
    }
    /**
     * @param {number} dir
     */
    set_signal(dir) {
        wasm.engine_set_signal(this.__wbg_ptr, dir);
    }
    /**
     * signal: -1 sol, 0 kapalı, 1 sağ.
     * @param {number} signal
     * @param {boolean} hazards
     */
    set_signals(signal, hazards) {
        wasm.engine_set_signals(this.__wbg_ptr, signal, hazards);
    }
    /**
     * @param {Float32Array | number[]} values
     */
    set_sky_clouds(values) {
        const ptr0 = passArrayF32ToWasm0(values, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_set_sky_clouds(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * starBrightness ve nebulaAmount (world-environment.js her kare).
     * @param {number} star_brightness
     * @param {number} nebula_amount
     */
    set_sky_stars(star_brightness, nebula_amount) {
        wasm.engine_set_sky_stars(this.__wbg_ptr, star_brightness, nebula_amount);
    }
    /**
     * scene.js starMap/nebulaMap: ham RGBA (flipY=false).
     * @param {number} sw
     * @param {number} sh
     * @param {Uint8Array | number[]} stars
     * @param {number} nw
     * @param {number} nh
     * @param {Uint8Array | number[]} nebula
     * @param {number} mw
     * @param {number} mh
     * @param {Uint8Array | number[]} moon
     */
    set_sky_textures(sw, sh, stars, nw, nh, nebula, mw, mh, moon) {
        const val4 = +sw;
        const val5 = +sh;
        const val6 = +nw;
        const val7 = +nh;
        const val8 = +mw;
        const val9 = +mh;
        let ptr0, len0, ptr1, len1, ptr2, len2;
        try {
            ptr0 = passArray8ToWasm0(stars, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArray8ToWasm0(nebula, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passArray8ToWasm0(moon, wasm.__wbindgen_malloc);
            len2 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        wasm.engine_set_sky_textures(this.__wbg_ptr, val4, val5, ptr0, len0, val6, val7, ptr1, len1, val8, val9, ptr2, len2);
    }
    /**
     * Tanı: lastik dumanını zorla (1 = tam patinaj); 0 = referans formülü.
     * @param {number} strength
     */
    set_smoke_debug(strength) {
        wasm.engine_set_smoke_debug(this.__wbg_ptr, strength);
    }
    /**
     * Geliştirme/test: başlangıcı haritada herhangi bir noktaya taşır (init_drive'dan önce çağrılmalı).
     * @param {number} x
     * @param {number} y
     * @param {number} z
     * @param {number} heading
     */
    set_spawn_override(x, y, z, heading) {
        wasm.engine_set_spawn_override(this.__wbg_ptr, x, y, z, heading);
    }
    /**
     * rainWeatherState.rain (etkin yağmur) ve weather.water — rain-splashes.js update girdisi.
     * @param {number} rain
     * @param {number} water
     */
    set_splash_weather(rain, water) {
        wasm.engine_set_splash_weather(this.__wbg_ptr, rain, water);
    }
    /**
     * STEER_HR düğümünün yerel Z ekseni (araç uzayında); referans bu eksen etrafında döndürür.
     * @param {number} x
     * @param {number} y
     * @param {number} z
     */
    set_steer_axis(x, y, z) {
        wasm.engine_set_steer_axis(this.__wbg_ptr, x, y, z);
    }
    /**
     * @param {number} x
     * @param {number} y
     * @param {number} z
     */
    set_steer_pivot(x, y, z) {
        wasm.engine_set_steer_pivot(this.__wbg_ptr, x, y, z);
    }
    /**
     * @param {number} minute
     * @param {number} daylight
     * @param {number} moon_visibility
     * @param {Float32Array | number[]} sun
     * @param {Float32Array | number[]} moon
     * @param {Float32Array | number[]} top
     * @param {Float32Array | number[]} bottom
     * @param {Float32Array | number[]} pollution
     * @param {Float32Array | number[]} sun_color
     * @param {number} sun_visibility
     */
    set_time_of_day(minute, daylight, moon_visibility, sun, moon, top, bottom, pollution, sun_color, sun_visibility) {
        const val7 = +minute;
        const val8 = +daylight;
        const val9 = +moon_visibility;
        const val10 = +sun_visibility;
        let ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3, ptr4, len4, ptr5, len5;
        try {
            ptr0 = passArrayF32ToWasm0(sun, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArrayF32ToWasm0(moon, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passArrayF32ToWasm0(top, wasm.__wbindgen_malloc);
            len2 = WASM_VECTOR_LEN;
            ptr3 = passArrayF32ToWasm0(bottom, wasm.__wbindgen_malloc);
            len3 = WASM_VECTOR_LEN;
            ptr4 = passArrayF32ToWasm0(pollution, wasm.__wbindgen_malloc);
            len4 = WASM_VECTOR_LEN;
            ptr5 = passArrayF32ToWasm0(sun_color, wasm.__wbindgen_malloc);
            len5 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr5) { wasm.__wbindgen_free(ptr5, len5 * 4, 4); }
            if (ptr4) { wasm.__wbindgen_free(ptr4, len4 * 4, 4); }
            if (ptr3) { wasm.__wbindgen_free(ptr3, len3 * 4, 4); }
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 4, 4); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 4, 4); }
            throw e;
        }
        const ret = wasm.engine_set_time_of_day(this.__wbg_ptr, val7, val8, val9, ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3, ptr4, len4, ptr5, len5, val10);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {Uint32Array | number[]} ids
     */
    set_traffic_closed_lanes(ids) {
        const ptr0 = passArray32ToWasm0(ids, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_set_traffic_closed_lanes(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * @param {Float32Array | number[]} data
     */
    set_traffic_guest_state(data) {
        const ptr0 = passArrayF32ToWasm0(data, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_set_traffic_guest_state(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * Fleet palettes in linear RGB (traffic-fleet.js modelColor).
     * @param {Float32Array | number[]} modern
     * @param {Float32Array | number[]} vintage
     */
    set_traffic_palettes(modern, vintage) {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passArrayF32ToWasm0(modern, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArrayF32ToWasm0(vintage, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 4, 4); }
            throw e;
        }
        wasm.engine_set_traffic_palettes(this.__wbg_ptr, ptr0, len0, ptr1, len1);
    }
    /**
     * vehicle.js `transmission` karşılığı (web/main.js sahibine API):
     * otomatik vites çekirdek `auto_shifter` yardımını açar/kapatır.
     * @param {boolean} auto
     */
    set_transmission_auto(auto) {
        wasm.engine_set_transmission_auto(this.__wbg_ptr, auto);
    }
    /**
     * @param {number} index
     * @returns {boolean}
     */
    set_tyre_compound(index) {
        const ret = wasm.engine_set_tyre_compound(this.__wbg_ptr, index);
        return ret !== 0;
    }
    /**
     * @param {number} rain
     * @param {number} wet
     * @param {number} water
     * @param {number} wiper_phase
     */
    set_weather_fx(rain, wet, water, wiper_phase) {
        wasm.engine_set_weather_fx(this.__wbg_ptr, rain, wet, water, wiper_phase);
    }
    /**
     * world-environment.js: weatherParticles.update girdileri (snow, snowSize, ash, ashSize, rüzgâr x/z, rüzgâr m/s, açıkhava, performance.now, sis yoğunluğu).
     * @param {number} snow
     * @param {number} snow_size
     * @param {number} ash
     * @param {number} ash_size
     * @param {number} wind_x
     * @param {number} wind_z
     * @param {number} wind_mps
     * @param {number} outdoor
     * @param {number} now_ms
     * @param {number} fog_density
     */
    set_weather_particles(snow, snow_size, ash, ash_size, wind_x, wind_z, wind_mps, outdoor, now_ms, fog_density) {
        wasm.engine_set_weather_particles(this.__wbg_ptr, snow, snow_size, ash, ash_size, wind_x, wind_z, wind_mps, outdoor, now_ms, fog_density);
    }
    /**
     * car-model.js wheels: düğümün ata ve dinlenme dünya matrisleri (hub matrisi düğümün yerel konum/dönüşünü değiştirir).
     * @param {number} idx
     * @param {Float32Array | number[]} parent
     * @param {Float32Array | number[]} world
     */
    set_wheel_node(idx, parent, world) {
        const val3 = +idx;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passArrayF32ToWasm0(parent, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArrayF32ToWasm0(world, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 4, 4); }
            throw e;
        }
        wasm.engine_set_wheel_node(this.__wbg_ptr, val3, ptr0, len0, ptr1, len1);
    }
    /**
     * Gerçek pencere açıklığı (`car-model.js` `windows.{driver,passenger}` karşılığı,
     * `windowTarget/travel` integrasyonu host tarafında; burada yalnız durum tutulur).
     * `side`: 0 = driver, 1 = passenger. Aralık dışı yuva yok sayılır.
     * İlk değer `0` (kapalı, referans ilk değeriyle aynı); uydurma açılma yok.
     * @param {number} side
     * @param {number} value
     */
    set_window_open(side, value) {
        wasm.engine_set_window_open(this.__wbg_ptr, side, value);
    }
    /**
     * Cam boncuk siminin kare yağmur beslemesi: `WorldEnv::apply_frame`
     * gerçek `RainOut::{local_rain, rain_exposure}` değerlerini yazar.
     * Beslenene kadar yağmur 0'dır (emisyon yok, uydurma girdi yok).
     * @param {number} rain
     * @param {number} exposure
     */
    set_windscreen_weather(rain, exposure) {
        wasm.engine_set_windscreen_weather(this.__wbg_ptr, rain, exposure);
    }
    /**
     * @param {number} side
     * @param {string} json
     */
    set_wiper_clip(side, json) {
        const val2 = +side;
        const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.engine_set_wiper_clip(this.__wbg_ptr, val2, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {Float32Array | number[]} hemi_sky
     * @param {Float32Array | number[]} hemi_ground
     * @param {Float32Array | number[]} moon_rgb
     * @param {Float32Array | number[]} sun_rgb
     */
    set_world_lights(hemi_sky, hemi_ground, moon_rgb, sun_rgb) {
        let ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3;
        try {
            ptr0 = passArrayF32ToWasm0(hemi_sky, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArrayF32ToWasm0(hemi_ground, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = passArrayF32ToWasm0(moon_rgb, wasm.__wbindgen_malloc);
            len2 = WASM_VECTOR_LEN;
            ptr3 = passArrayF32ToWasm0(sun_rgb, wasm.__wbindgen_malloc);
            len3 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr3) { wasm.__wbindgen_free(ptr3, len3 * 4, 4); }
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 4, 4); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 4, 4); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 4, 4); }
            throw e;
        }
        const ret = wasm.engine_set_world_lights(this.__wbg_ptr, ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {number} count
     */
    spawn_traffic(count) {
        wasm.engine_spawn_traffic(this.__wbg_ptr, count);
    }
    /**
     * @param {number} dt
     * @param {boolean} playing
     * @param {boolean} collision_ready
     * @param {boolean} pad
     * @param {boolean} handbrake
     * @param {number} shift
     * @param {number} throttle
     * @param {number} brake
     * @param {number} steer
     * @param {number} steering_speed
     * @param {number} steering_filter
     * @param {number} speed_sensitivity
     */
    step_frame(dt, playing, collision_ready, pad, handbrake, shift, throttle, brake, steer, steering_speed, steering_filter, speed_sensitivity) {
        const ret = wasm.engine_step_frame(this.__wbg_ptr, dt, playing, collision_ready, pad, handbrake, shift, throttle, brake, steer, steering_speed, steering_filter, speed_sensitivity);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @returns {Float32Array}
     */
    take_traffic_hits() {
        const ret = wasm.engine_take_traffic_hits(this.__wbg_ptr);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * @returns {string}
     */
    telemetry_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_telemetry_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * @param {number} dt
     * @param {number} input_mask
     * @param {number} gear_pulse
     */
    tick(dt, input_mask, gear_pulse) {
        const ret = wasm.engine_tick(this.__wbg_ptr, dt, input_mask, gear_pulse);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {number} dt
     * @param {number} pad_shift
     */
    tick_controls(dt, pad_shift) {
        const ret = wasm.engine_tick_controls(this.__wbg_ptr, dt, pad_shift);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {number} dt
     * @param {number} input_mask
     * @param {number} gear_pulse
     * @param {number} steer
     * @param {number} throttle
     * @param {number} brake
     * @param {number} steering_speed
     * @param {number} steering_filter
     * @param {number} speed_sensitivity
     */
    tick_gamepad(dt, input_mask, gear_pulse, steer, throttle, brake, steering_speed, steering_filter, speed_sensitivity) {
        const ret = wasm.engine_tick_gamepad(this.__wbg_ptr, dt, input_mask, gear_pulse, steer, throttle, brake, steering_speed, steering_filter, speed_sensitivity);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {number} dt
     * @param {boolean} handbrake
     * @param {number} shift
     * @param {number} throttle
     * @param {number} brake
     * @param {number} steer
     * @param {number} steering_speed
     * @param {number} steering_filter
     * @param {number} speed_sensitivity
     */
    tick_pad_controls(dt, handbrake, shift, throttle, brake, steer, steering_speed, steering_filter, speed_sensitivity) {
        const ret = wasm.engine_tick_pad_controls(this.__wbg_ptr, dt, handbrake, shift, throttle, brake, steer, steering_speed, steering_filter, speed_sensitivity);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * AC detay dokusu: lineer-formatla yüklenir (sRGB base'den ayrı), tekrar-sarmalı örneklenir.
     * @param {TrafficVehicle} vehicle
     * @param {number} image_index
     * @param {number} w
     * @param {number} h
     * @param {number} mips
     * @param {boolean} bc7
     * @param {Uint8Array | number[]} data
     */
    traffic_add_detail_texture(vehicle, image_index, w, h, mips, bc7, data) {
        _assertClass(vehicle, TrafficVehicle);
        const val2 = +image_index;
        const val3 = +w;
        const val4 = +h;
        const val5 = +mips;
        const val6 = +bc7;
        const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_traffic_add_detail_texture(this.__wbg_ptr, vehicle.__wbg_ptr, val2, val3, val4, val5, val6, ptr0, len0);
    }
    /**
     * @param {TrafficVehicle} vehicle
     * @param {number} image_index
     * @param {number} w
     * @param {number} h
     * @param {number} mips
     * @param {boolean} bc7
     * @param {Uint8Array | number[]} data
     */
    traffic_add_texture(vehicle, image_index, w, h, mips, bc7, data) {
        _assertClass(vehicle, TrafficVehicle);
        const val2 = +image_index;
        const val3 = +w;
        const val4 = +h;
        const val5 = +mips;
        const val6 = +bc7;
        const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_traffic_add_texture(this.__wbg_ptr, vehicle.__wbg_ptr, val2, val3, val4, val5, val6, ptr0, len0);
    }
    /**
     * @param {TrafficFleet} fleet
     */
    traffic_apply_palettes(fleet) {
        _assertClass(fleet, TrafficFleet);
        wasm.engine_traffic_apply_palettes(this.__wbg_ptr, fleet.__wbg_ptr);
    }
    /**
     * Yol ve dönüş verisini yükler; JSON { lanes } döner.
     * @param {TrafficFleet} fleet
     * @returns {string}
     */
    traffic_apply_roads(fleet) {
        let deferred2_0;
        let deferred2_1;
        try {
            _assertClass(fleet, TrafficFleet);
            const ret = wasm.engine_traffic_apply_roads(this.__wbg_ptr, fleet.__wbg_ptr);
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    /**
     * @param {TrafficVehicle} vehicle
     */
    traffic_begin(vehicle) {
        _assertClass(vehicle, TrafficVehicle);
        wasm.engine_traffic_begin(this.__wbg_ptr, vehicle.__wbg_ptr);
    }
    /**
     * @param {TrafficVehicle} vehicle
     */
    traffic_finish(vehicle) {
        _assertClass(vehicle, TrafficVehicle);
        wasm.engine_traffic_finish(this.__wbg_ptr, vehicle.__wbg_ptr);
    }
    /**
     * WebGPU timestamp-query ile geçiş başına GPU ms (kapalıyken maliyet yok). `gpu_profile_json`: {supported, frames, passes:[[ad, ortalama, son, adet]]}.
     * [ana görünümde trafik üçgenleri, trafik draw call'ları]
     * @returns {Float64Array}
     */
    traffic_stats() {
        const ret = wasm.engine_traffic_stats(this.__wbg_ptr);
        var v1 = getArrayF64FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 8, 8);
        return v1;
    }
    /**
     * @returns {Float32Array}
     */
    tyre_indices() {
        const ret = wasm.engine_tyre_indices(this.__wbg_ptr);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * @param {number} dt
     * @param {number} now
     * @returns {number}
     */
    update_instruments(dt, now) {
        const ret = wasm.engine_update_instruments(this.__wbg_ptr, dt, now);
        return ret >>> 0;
    }
    /**
     * @param {number} dt
     * @param {boolean} mouse
     * @param {number} x
     * @param {number} y
     */
    update_look(dt, mouse, x, y) {
        wasm.engine_update_look(this.__wbg_ptr, dt, mouse, x, y);
    }
    /**
     * @param {number} dt
     * @param {number} mode
     * @param {number} rain
     * @param {number} wet
     * @param {number} water
     * @returns {number}
     */
    update_wipers(dt, mode, rain, wet, water) {
        const ret = wasm.engine_update_wipers(this.__wbg_ptr, dt, mode, rain, wet, water);
        return ret;
    }
    /**
     * @param {number} id
     * @param {number} width
     * @param {number} height
     * @param {Uint8Array | number[]} rgba
     */
    upload_car_base_rgba_linear(id, width, height, rgba) {
        const val2 = +id;
        const val3 = +width;
        const val4 = +height;
        const ptr0 = passArray8ToWasm0(rgba, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_upload_car_base_rgba_linear(this.__wbg_ptr, val2, val3, val4, ptr0, len0);
    }
    /**
     * @param {number} id
     * @param {number} width
     * @param {number} height
     * @param {Uint8Array | number[]} rgba
     */
    upload_car_base_rgba_texture(id, width, height, rgba) {
        const val2 = +id;
        const val3 = +width;
        const val4 = +height;
        const ptr0 = passArray8ToWasm0(rgba, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_upload_car_base_rgba_texture(this.__wbg_ptr, val2, val3, val4, ptr0, len0);
    }
    /**
     * @param {number} id
     * @param {number} width
     * @param {number} height
     * @param {Uint8Array | number[]} rgba
     */
    upload_car_rgba_linear(id, width, height, rgba) {
        const val2 = +id;
        const val3 = +width;
        const val4 = +height;
        const ptr0 = passArray8ToWasm0(rgba, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_upload_car_rgba_linear(this.__wbg_ptr, val2, val3, val4, ptr0, len0);
    }
    /**
     * @param {number} id
     * @param {number} width
     * @param {number} height
     * @param {Uint8Array | number[]} rgba
     */
    upload_car_rgba_texture(id, width, height, rgba) {
        const val2 = +id;
        const val3 = +width;
        const val4 = +height;
        const ptr0 = passArray8ToWasm0(rgba, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.engine_upload_car_rgba_texture(this.__wbg_ptr, val2, val3, val4, ptr0, len0);
    }
    /**
     * @param {string} path
     * @param {Uint8Array | number[]} bytes
     */
    upload_dds_linear(path, bytes) {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(path, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArray8ToWasm0(bytes, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.engine_upload_dds_linear(this.__wbg_ptr, ptr0, len0, ptr1, len1);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * @param {string} path
     * @param {Uint8Array | number[]} bytes
     */
    upload_dds_texture(path, bytes) {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(path, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArray8ToWasm0(bytes, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.engine_upload_dds_texture(this.__wbg_ptr, ptr0, len0, ptr1, len1);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * GPU pane tablosunu gerçek çerçevelerden kurar (tüketici kancası).
     * Sıra `PANE_NAMES` yuvasıdır; kaynakta olmayan yuva etkisiz yazılır
     * (uydurma rect yok). Kapı kapalı (`GLASS_WATER_LIVE = false`) iken
     * yalnız tampon güncellenir, çizim/dispatch tetiklenmez. Döner: etkin
     * giriş sayısı.
     *
     * Aynı çağrı gerçek proxy optik çorbasını da yükler
     * (`car_loader::GlassRainPane::proxy_*` → `upload_glass_proxy`;
     * `glass-refraction.js` `createEntries` karşılığı). Proxy boşsa optik
     * çizim yok demektir (kapı gerekçesi).
     * @returns {number}
     */
    upload_glass_panes() {
        const ret = wasm.engine_upload_glass_panes(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @param {string} path
     * @param {number} width
     * @param {number} height
     * @param {Uint8Array | number[]} rgba
     * @param {boolean} srgb
     */
    upload_map_rgba(path, width, height, rgba, srgb) {
        const val3 = +width;
        const val4 = +height;
        const val5 = +srgb;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(path, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArray8ToWasm0(rgba, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        wasm.engine_upload_map_rgba(this.__wbg_ptr, ptr0, len0, val3, val4, ptr1, len1, val5);
    }
    /**
     * Exact remote R35 exterior skin textures (`AOBODY3`, `spoilAO`,
     * `Plate_D`, `caliper_detail`, `metal_detail_rim`, etc.).
     * `linear = true` uploads as Unorm, else sRGB (mipmapped like car textures).
     * @param {string} skin_id
     * @param {number} tex_id
     * @param {number} w
     * @param {number} h
     * @param {Uint8Array | number[]} data
     * @param {boolean} linear
     */
    upload_remote_skin_rgba(skin_id, tex_id, w, h, data, linear) {
        const val3 = +tex_id;
        const val4 = +w;
        const val5 = +h;
        const val6 = +linear;
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(skin_id, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passArray8ToWasm0(data, wasm.__wbindgen_malloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        wasm.engine_upload_remote_skin_rgba(this.__wbg_ptr, ptr0, len0, val3, val4, val5, ptr1, len1, val6);
    }
    /**
     * Boncuk simi durumu (tanı): canlı boncuk + sayaçlar + besleme. Kapı
     * (`GLASS_WATER_LIVE`) kapalı kalır; piksel iddiası yok.
     * @returns {string}
     */
    windscreen_status() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_windscreen_status(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Gerçek `wiperDirt` çıktısı (256 kir texeli, tanı/doğrulama için).
     * @returns {Float32Array}
     */
    windscreen_wiper_dirt() {
        const ret = wasm.engine_windscreen_wiper_dirt(this.__wbg_ptr);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * Silecek lastik uçları (üretim verisi, tanı): her dilimde bağ
     * pozundaki lokal/araç uzayı uçlar + eksen + kaynak/pane.
     * @returns {string}
     */
    wiper_blades_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.engine_wiper_blades_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Fizik çekirdeği ışın sorgusu (map.physics.core.track_ray_distance): isabet yoksa sonsuz.
     * @param {number} ox
     * @param {number} oy
     * @param {number} oz
     * @param {number} dx
     * @param {number} dy
     * @param {number} dz
     * @param {number} length
     * @returns {number}
     */
    world_ray(ox, oy, oz, dx, dy, dz, length) {
        const ret = wasm.engine_world_ray(this.__wbg_ptr, ox, oy, oz, dx, dy, dz, length);
        return ret;
    }
    /**
     * @param {number} delta
     */
    zoom_exterior(delta) {
        wasm.engine_zoom_exterior(this.__wbg_ptr, delta);
    }
}
if (Symbol.dispose) Engine.prototype[Symbol.dispose] = Engine.prototype.free;

export class GamepadControls {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        GamepadControlsFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_gamepadcontrols_free(ptr, 0);
    }
    constructor() {
        const ret = wasm.gamepadcontrols_new();
        this.__wbg_ptr = ret;
        GamepadControlsFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * `null` (devre dışı/yok) veya main.js'in beklediği alanlarla nesne.
     * @param {boolean} enabled
     * @param {number} steering_deadzone
     * @returns {any}
     */
    poll(enabled, steering_deadzone) {
        const ret = wasm.gamepadcontrols_poll(this.__wbg_ptr, enabled, steering_deadzone);
        return ret;
    }
    suspend() {
        wasm.gamepadcontrols_suspend(this.__wbg_ptr);
    }
}
if (Symbol.dispose) GamepadControls.prototype[Symbol.dispose] = GamepadControls.prototype.free;

export class MapStream {
    static __wrap(ptr) {
        const obj = Object.create(MapStream.prototype);
        obj.__wbg_ptr = ptr;
        MapStreamFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        MapStreamFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_mapstream_free(ptr, 0);
    }
    /**
     * @returns {boolean}
     */
    collision_busy() {
        const ret = wasm.mapstream_collision_busy(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * @param {number} x
     * @param {number} z
     * @returns {boolean}
     */
    collision_ready(x, z) {
        const ret = wasm.mapstream_collision_ready(this.__wbg_ptr, x, z);
        return ret !== 0;
    }
    /**
     * `base`: "/maps/srp-093/". Manifesti kendisi indirir (tarayıcı önbelleği JS okumasıyla paylaşılır).
     * @param {string} base
     * @returns {Promise<MapStream>}
     */
    static create(base) {
        const ptr0 = passStringToWasm0(base, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.mapstream_create(ptr0, len0);
        return ret;
    }
    /**
     * @returns {string}
     */
    last_error() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.mapstream_last_error(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Spawn çevresini bekleyen ön yükleme: çarpışma yayımlanır, 450 m içindeki render karoları yüklenir.
     * @param {number} x
     * @param {number} z
     */
    prepare_begin(x, z) {
        wasm.mapstream_prepare_begin(this.__wbg_ptr, x, z);
    }
    prepare_cancel() {
        wasm.mapstream_prepare_cancel(this.__wbg_ptr);
    }
    /**
     * 0 = sürüyor, 1 = bitti, 2 = hata (`last_error`).
     * @returns {number}
     */
    prepare_status() {
        const ret = wasm.mapstream_prepare_status(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * shutoko-map.js `buildTunnelPortals` girdisi: `acoustics.json` içeriği.
     * `set_acoustic_zones_json` ile beslenir; boşken `isOccluded` fail-open (false) — JS ile aynı.
     * @param {string} json
     * @returns {string}
     */
    set_acoustic_zones_json(json) {
        let deferred3_0;
        let deferred3_1;
        try {
            const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.mapstream_set_acoustic_zones_json(this.__wbg_ptr, ptr0, len0);
            var ptr2 = ret[0];
            var len2 = ret[1];
            if (ret[3]) {
                ptr2 = 0; len2 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred3_0 = ptr2;
            deferred3_1 = len2;
            return getStringFromWasm0(ptr2, len2);
        } finally {
            wasm.__wbindgen_free(deferred3_0, deferred3_1, 1);
        }
    }
    /**
     * @returns {string}
     */
    stats_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.mapstream_stats_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Her kare çağrılır: biten indirmeleri motora yükler, canlı akışı (`stream`) ve ön yüklemeyi yürütür.
     * `stream = false` ise (başlangıç noktası hazırlanırken) yalnız ön yükleme ve yüklemeler ilerler.
     * @param {Engine} engine
     * @param {number} x
     * @param {number} z
     * @param {number} heading
     * @param {number} speed
     * @param {boolean} stream
     */
    update(engine, x, z, heading, speed, stream) {
        _assertClass(engine, Engine);
        wasm.mapstream_update(this.__wbg_ptr, engine.__wbg_ptr, x, z, heading, speed, stream);
    }
}
if (Symbol.dispose) MapStream.prototype[Symbol.dispose] = MapStream.prototype.free;

export class TrafficFleet {
    static __wrap(ptr) {
        const obj = Object.create(TrafficFleet.prototype);
        obj.__wbg_ptr = ptr;
        TrafficFleetFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        TrafficFleetFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_trafficfleet_free(ptr, 0);
    }
    /**
     * `with_fleet = false`: yalnız yol ve dönüş verisi (spawn değişiminde).
     * @param {string} profile
     * @param {boolean} with_fleet
     * @returns {Promise<TrafficFleet>}
     */
    static fetch(profile, with_fleet) {
        const val2 = +with_fleet;
        const ptr0 = passStringToWasm0(profile, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.trafficfleet_fetch(ptr0, len0, val2);
        return ret;
    }
    /**
     * @param {number} index
     * @returns {Promise<TrafficVehicle>}
     */
    load_vehicle(index) {
        const ret = wasm.trafficfleet_load_vehicle(this.__wbg_ptr, index);
        return ret;
    }
    /**
     * Yüklenecek araçların (engelli olmayan, `near` modeli olan) fleet.json dizinleri.
     * @returns {Uint32Array}
     */
    vehicle_indices() {
        const ret = wasm.trafficfleet_vehicle_indices(this.__wbg_ptr);
        var v1 = getArrayU32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
}
if (Symbol.dispose) TrafficFleet.prototype[Symbol.dispose] = TrafficFleet.prototype.free;

export class TrafficVehicle {
    static __wrap(ptr) {
        const obj = Object.create(TrafficVehicle.prototype);
        obj.__wbg_ptr = ptr;
        TrafficVehicleFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        TrafficVehicleFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_trafficvehicle_free(ptr, 0);
    }
    /**
     * @returns {string}
     */
    id() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.trafficvehicle_id(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * @param {number} k
     * @returns {Uint8Array}
     */
    image_bytes(k) {
        const ret = wasm.trafficvehicle_image_bytes(this.__wbg_ptr, k);
        var v1 = getArrayU8FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
        return v1;
    }
    /**
     * @returns {string}
     */
    images_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.trafficvehicle_images_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
}
if (Symbol.dispose) TrafficVehicle.prototype[Symbol.dispose] = TrafficVehicle.prototype.free;

export class WorldEnv {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        WorldEnvFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_worldenv_free(ptr, 0);
    }
    /**
     * @param {Engine} engine
     * @param {number} dt
     * @param {number} mode
     * @param {number} now_ms
     * @param {number} moon_r
     * @param {number} moon_g
     * @param {number} moon_b
     * @param {number} boost_x
     * @param {number} boost_y
     * @param {number} boost_z
     * @param {number} offset_x
     * @param {number} offset_y
     * @param {number} horizon
     * @returns {number}
     */
    apply_frame(engine, dt, mode, now_ms, moon_r, moon_g, moon_b, boost_x, boost_y, boost_z, offset_x, offset_y, horizon) {
        _assertClass(engine, Engine);
        const ret = wasm.worldenv_apply_frame(this.__wbg_ptr, engine.__wbg_ptr, dt, mode, now_ms, moon_r, moon_g, moon_b, boost_x, boost_y, boost_z, offset_x, offset_y, horizon);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        return ret[0];
    }
    /**
     * @returns {Float32Array}
     */
    cloud_uniforms() {
        const ret = wasm.worldenv_cloud_uniforms(this.__wbg_ptr);
        var v1 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * Hava: bilinmeyen/ana isim için dayCycle'dan bağımsız başlangıç (test/hata ayıklama).
     * @param {number} minutes
     * @returns {string}
     */
    cycle_at(minutes) {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.worldenv_cycle_at(this.__wbg_ptr, minutes);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * @returns {string}
     */
    day_cycle() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.worldenv_day_cycle(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * @returns {string}
     */
    frame_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.worldenv_frame_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * init: {star, pollutionTint:[r,g,b], moonMie:[r,g,b], ambientIntensity, ambientColor:[r,g,b], baseCloudTint:[r,g,b]}
     * @param {string} init_json
     */
    constructor(init_json) {
        const ptr0 = passStringToWasm0(init_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.worldenv_new(ptr0, len0);
        this.__wbg_ptr = ret;
        WorldEnvFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * browserWeatherData (pure-apps weatherProfile + parçacık ayarları)
     * @param {string} json_str
     */
    set_browser(json_str) {
        const ptr0 = passStringToWasm0(json_str, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.worldenv_set_browser(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * browserDynamics: `{...PURE_DYNAMICS_DEFAULTS, ...settings}`
     * @param {string} json_str
     */
    set_dynamics(json_str) {
        const ptr0 = passStringToWasm0(json_str, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.worldenv_set_dynamics(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * browserOverrides (eksik alan → referansın `?? 1` / `!== false` varsayılanı)
     * @param {string} json_str
     */
    set_overrides(json_str) {
        const ptr0 = passStringToWasm0(json_str, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.worldenv_set_overrides(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * setTimeOfDay → dayCycle (JSON)
     * @param {number} minutes
     * @returns {string}
     */
    set_time_of_day(minutes) {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.worldenv_set_time_of_day(this.__wbg_ptr, minutes);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * setWeather(name, overrides). Bilinmeyen isimde false döner (hedef değişmez).
     * @param {string} name
     * @param {string} overrides_json
     * @returns {boolean}
     */
    set_weather(name, overrides_json) {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(overrides_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.worldenv_set_weather(this.__wbg_ptr, ptr0, len0, ptr1, len1);
        return ret !== 0;
    }
    /**
     * Kare güncellemesi. `input` düzeni:
     * [dt, time, interior, mapPresent, posPresent, x, y, z, speed, eyeX, eyeY, eyeZ, lookX, lookY, lookZ, routeTunnel, coreRay, renderRay]
     * `probe(kind, a0..a6)`: kind 0 = track_ray_distance (mesafe veya Infinity), 1 = renderRayBlocked (bool), 2 = akustik bölge (a0..a2 = konum → sayı).
     * @param {Float64Array | number[]} input
     * @param {Function} probe
     * @returns {string}
     */
    update(input, probe) {
        let deferred2_0;
        let deferred2_1;
        try {
            const ptr0 = passArrayF64ToWasm0(input, wasm.__wbindgen_malloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.worldenv_update(this.__wbg_ptr, ptr0, len0, probe);
            deferred2_0 = ret[0];
            deferred2_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    /**
     * main.js CarLightmap bloğu: hava/ışık değerleri Rust çerçevesinden okunur, doku doğrudan renderer'a yazılır.
     * @param {Engine} engine
     * @param {number} dt
     * @param {number} yaw
     */
    update_car_lightmap(engine, dt, yaw) {
        _assertClass(engine, Engine);
        wasm.worldenv_update_car_lightmap(this.__wbg_ptr, engine.__wbg_ptr, dt, yaw);
    }
    /**
     * `RustPureCloudsV2.update` + `apply_clouds`: PureCloudField simülasyonu ve 32 float'lık instance verisi Rust
     * belleğinde kalır; renderer'a doğrudan bu bellekten yazılır (JS'e instanceData geçmez).
     * `eye_*` kamera dünya konumu, `pos_*` native araç konumu (yoksa 0).
     * @param {Engine} engine
     * @param {number} dt
     * @param {number} eye_x
     * @param {number} eye_y
     * @param {number} eye_z
     * @param {number} pos_x
     * @param {number} pos_z
     */
    update_clouds(engine, dt, eye_x, eye_y, eye_z, pos_x, pos_z) {
        _assertClass(engine, Engine);
        wasm.worldenv_update_clouds(this.__wbg_ptr, engine.__wbg_ptr, dt, eye_x, eye_y, eye_z, pos_x, pos_z);
    }
    /**
     * @param {Float64Array | number[]} input
     * @param {Function} probe
     * @param {Float64Array} output
     * @returns {boolean}
     */
    update_live(input, probe, output) {
        const ptr0 = passArrayF64ToWasm0(input, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.worldenv_update_live(this.__wbg_ptr, ptr0, len0, probe, output);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        return ret[0] !== 0;
    }
    /**
     * @returns {string[]}
     */
    weather_names() {
        const ret = wasm.worldenv_weather_names(this.__wbg_ptr);
        var v1 = getArrayJsValueFromWasm0(ret[0], ret[1]);
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
}
if (Symbol.dispose) WorldEnv.prototype[Symbol.dispose] = WorldEnv.prototype.free;

/**
 * @returns {string}
 */
export function car_display_specs() {
    let deferred1_0;
    let deferred1_1;
    try {
        const ret = wasm.car_display_specs();
        deferred1_0 = ret[0];
        deferred1_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
    }
}

/**
 * @returns {Float64Array}
 */
export function cpu_frame_summary() {
    const ret = wasm.cpu_frame_summary();
    var v1 = getArrayF64FromWasm0(ret[0], ret[1]).slice();
    wasm.__wbindgen_free(ret[0], ret[1] * 8, 8);
    return v1;
}

/**
 * @returns {Float64Array}
 */
export function frame_history() {
    const ret = wasm.frame_history();
    var v1 = getArrayF64FromWasm0(ret[0], ret[1]).slice();
    wasm.__wbindgen_free(ret[0], ret[1] * 8, 8);
    return v1;
}

/**
 * @param {number} limit
 */
export function set_frame_limit(limit) {
    wasm.set_frame_limit(limit);
}

/**
 * @param {Function} callback
 * @param {number} now
 * @param {number} limit
 */
export function start_loop(callback, now, limit) {
    const ret = wasm.start_loop(callback, now, limit);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

export function stop_loop() {
    wasm.stop_loop();
}
function __wbg_get_imports() {
    const import0 = {
        __proto__: null,
        __wbg_Error_208446807d0d1e30: function(arg0, arg1) {
            const ret = Error(getStringFromWasm0(arg0, arg1));
            return ret;
        },
        __wbg_Window_cf67da1fb12d51da: function(arg0) {
            const ret = arg0.Window;
            return ret;
        },
        __wbg_WorkerGlobalScope_6780b2e2ad7552b5: function(arg0) {
            const ret = arg0.WorkerGlobalScope;
            return ret;
        },
        __wbg___wbindgen_boolean_get_4f1baf9a00be3c74: function(arg0) {
            const v = arg0;
            const ret = typeof(v) === 'boolean' ? v : undefined;
            return isLikeNone(ret) ? 0xFFFFFF : ret ? 1 : 0;
        },
        __wbg___wbindgen_debug_string_f249a2a76caa9a55: function(arg0, arg1) {
            const ret = debugString(arg1);
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg___wbindgen_is_function_741ff2bb612836f5: function(arg0) {
            const ret = typeof(arg0) === 'function';
            return ret;
        },
        __wbg___wbindgen_is_null_c22311b1cc228e3a: function(arg0) {
            const ret = arg0 === null;
            return ret;
        },
        __wbg___wbindgen_is_undefined_be5b34249ff1fc15: function(arg0) {
            const ret = arg0 === undefined;
            return ret;
        },
        __wbg___wbindgen_number_get_934b640d0889af78: function(arg0, arg1) {
            const obj = arg1;
            const ret = typeof(obj) === 'number' ? obj : undefined;
            getDataViewMemory0().setFloat64((arg0 >>> 0) + 8 * 1, isLikeNone(ret) ? 0 : ret, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, !isLikeNone(ret), true);
        },
        __wbg___wbindgen_rethrow_d953c34c2e20677f: function(arg0) {
            throw arg0;
        },
        __wbg___wbindgen_string_get_7ce8eee7fd327545: function(arg0, arg1) {
            const obj = arg1;
            const ret = typeof(obj) === 'string' ? obj : undefined;
            var ptr1 = isLikeNone(ret) ? 0 : passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            var len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg___wbindgen_throw_4c88d8bf264fd984: function(arg0, arg1) {
            throw new Error(getStringFromWasm0(arg0, arg1));
        },
        __wbg__wbg_cb_unref_09736879a3f67559: function(arg0) {
            arg0._wbg_cb_unref();
        },
        __wbg_apply_bfe2b07b146427e2: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.apply(arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_arrayBuffer_2c99a9ba14ba536c: function() { return handleError(function (arg0) {
            const ret = arg0.arrayBuffer();
            return ret;
        }, arguments); },
        __wbg_axes_27b88b4eb3f1c9e8: function(arg0) {
            const ret = arg0.axes;
            return ret;
        },
        __wbg_beginComputePass_097033d61ef8af0f: function(arg0, arg1) {
            const ret = arg0.beginComputePass(arg1);
            return ret;
        },
        __wbg_beginRenderPass_48136d232ff2fb11: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.beginRenderPass(arg1);
            return ret;
        }, arguments); },
        __wbg_blob_00496e3276756b57: function() { return handleError(function (arg0) {
            const ret = arg0.blob();
            return ret;
        }, arguments); },
        __wbg_buffer_aca05a93c046db1a: function(arg0) {
            const ret = arg0.buffer;
            return ret;
        },
        __wbg_buttons_94a35f2b0c63a35a: function(arg0) {
            const ret = arg0.buttons;
            return ret;
        },
        __wbg_call_23089ef18de8d8c3: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4, arg5) {
            const ret = arg0.call(arg1, arg2, arg3, arg4, arg5);
            return ret;
        }, arguments); },
        __wbg_call_a410eb4b59ed5965: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.call(arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_cancelAnimationFrame_c0d19c5f7cfd7aae: function() { return handleError(function (arg0, arg1) {
            arg0.cancelAnimationFrame(arg1);
        }, arguments); },
        __wbg_carassets_new: function(arg0) {
            const ret = CarAssets.__wrap(arg0);
            return ret;
        },
        __wbg_close_b4ebb04d70c95184: function(arg0) {
            arg0.close();
        },
        __wbg_configure_ba34abd53780af93: function() { return handleError(function (arg0, arg1) {
            arg0.configure(arg1);
        }, arguments); },
        __wbg_connected_26ebb89ef63ebae6: function(arg0) {
            const ret = arg0.connected;
            return ret;
        },
        __wbg_construct_8670bb4c2b062969: function() { return handleError(function (arg0, arg1) {
            const ret = Reflect.construct(arg0, arg1);
            return ret;
        }, arguments); },
        __wbg_copyBufferToBuffer_db6a33fbf817b86f: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4, arg5) {
            arg0.copyBufferToBuffer(arg1, arg2, arg3, arg4, arg5);
        }, arguments); },
        __wbg_copyTextureToTexture_550f8872529d8127: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            arg0.copyTextureToTexture(arg1, arg2, arg3);
        }, arguments); },
        __wbg_createBindGroupLayout_361b4129db214524: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.createBindGroupLayout(arg1);
            return ret;
        }, arguments); },
        __wbg_createBindGroup_3bccbd7517f0708e: function(arg0, arg1) {
            const ret = arg0.createBindGroup(arg1);
            return ret;
        },
        __wbg_createBuffer_5af24c32f25d7e90: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.createBuffer(arg1);
            return ret;
        }, arguments); },
        __wbg_createCommandEncoder_48a406baaa084912: function(arg0, arg1) {
            const ret = arg0.createCommandEncoder(arg1);
            return ret;
        },
        __wbg_createComputePipeline_4efb4ca205a4b557: function(arg0, arg1) {
            const ret = arg0.createComputePipeline(arg1);
            return ret;
        },
        __wbg_createImageBitmap_540bab0e44380edb: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.createImageBitmap(arg1);
            return ret;
        }, arguments); },
        __wbg_createPipelineLayout_f668b6fbdf877ab3: function(arg0, arg1) {
            const ret = arg0.createPipelineLayout(arg1);
            return ret;
        },
        __wbg_createQuerySet_d401f211fba5b514: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.createQuerySet(arg1);
            return ret;
        }, arguments); },
        __wbg_createRenderBundleEncoder_a8df71b05f706858: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.createRenderBundleEncoder(arg1);
            return ret;
        }, arguments); },
        __wbg_createRenderPipeline_7001840beafefb73: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.createRenderPipeline(arg1);
            return ret;
        }, arguments); },
        __wbg_createSampler_62cca6d739eaa62a: function(arg0, arg1) {
            const ret = arg0.createSampler(arg1);
            return ret;
        },
        __wbg_createShaderModule_1b0812f3a4503221: function(arg0, arg1) {
            const ret = arg0.createShaderModule(arg1);
            return ret;
        },
        __wbg_createTexture_701072deb7c2b006: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.createTexture(arg1);
            return ret;
        }, arguments); },
        __wbg_createView_49c3dfbbb459d385: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.createView(arg1);
            return ret;
        }, arguments); },
        __wbg_data_bf4b5c8a5fc46441: function(arg0, arg1) {
            const ret = arg1.data;
            const ptr1 = passArray8ToWasm0(ret, wasm.__wbindgen_malloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_dispatchWorkgroups_1b750cb68e2eb693: function(arg0, arg1, arg2, arg3) {
            arg0.dispatchWorkgroups(arg1 >>> 0, arg2 >>> 0, arg3 >>> 0);
        },
        __wbg_document_3b5c3071b43e97ee: function(arg0) {
            const ret = arg0.document;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_drawImage_994bfc06f5293ebd: function() { return handleError(function (arg0, arg1, arg2, arg3) {
            arg0.drawImage(arg1, arg2, arg3);
        }, arguments); },
        __wbg_drawIndexedIndirect_ec9f57ae2d41cd3a: function(arg0, arg1, arg2) {
            arg0.drawIndexedIndirect(arg1, arg2);
        },
        __wbg_drawIndexed_23f855d99c2d0902: function(arg0, arg1, arg2, arg3, arg4, arg5) {
            arg0.drawIndexed(arg1 >>> 0, arg2 >>> 0, arg3 >>> 0, arg4, arg5 >>> 0);
        },
        __wbg_drawIndexed_fd47a285c65bc454: function(arg0, arg1, arg2, arg3, arg4, arg5) {
            arg0.drawIndexed(arg1 >>> 0, arg2 >>> 0, arg3 >>> 0, arg4, arg5 >>> 0);
        },
        __wbg_draw_754f5b2022d90fd7: function(arg0, arg1, arg2, arg3, arg4) {
            arg0.draw(arg1 >>> 0, arg2 >>> 0, arg3 >>> 0, arg4 >>> 0);
        },
        __wbg_end_1300dc816a60c7ab: function(arg0) {
            arg0.end();
        },
        __wbg_end_fd65a01a19361ec7: function(arg0) {
            arg0.end();
        },
        __wbg_engine_new: function(arg0) {
            const ret = Engine.__wrap(arg0);
            return ret;
        },
        __wbg_error_757e9472f8410341: function(arg0, arg1) {
            let deferred0_0;
            let deferred0_1;
            try {
                deferred0_0 = arg0;
                deferred0_1 = arg1;
                console.error(getStringFromWasm0(arg0, arg1));
            } finally {
                wasm.__wbindgen_free(deferred0_0, deferred0_1, 1);
            }
        },
        __wbg_executeBundles_7ee5bf07f5eed7c9: function(arg0, arg1) {
            arg0.executeBundles(arg1);
        },
        __wbg_features_75ae263739edbe15: function(arg0) {
            const ret = arg0.features;
            return ret;
        },
        __wbg_fetch_c30fc2ed77d76a76: function(arg0, arg1, arg2) {
            const ret = arg0.fetch(getStringFromWasm0(arg1, arg2));
            return ret;
        },
        __wbg_finish_2440fb64e53f7d5a: function(arg0, arg1) {
            const ret = arg0.finish(arg1);
            return ret;
        },
        __wbg_finish_4b40810f0b577bc2: function(arg0) {
            const ret = arg0.finish();
            return ret;
        },
        __wbg_finish_ba01d4ab282f1ef1: function(arg0, arg1) {
            const ret = arg0.finish(arg1);
            return ret;
        },
        __wbg_finish_d542b34b7bc3dded: function(arg0) {
            const ret = arg0.finish();
            return ret;
        },
        __wbg_getBindGroupLayout_e89dcfe6160ced16: function(arg0, arg1) {
            const ret = arg0.getBindGroupLayout(arg1 >>> 0);
            return ret;
        },
        __wbg_getContext_1938edb9a972f63d: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.getContext(getStringFromWasm0(arg1, arg2));
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        }, arguments); },
        __wbg_getContext_d93f904b714852ae: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.getContext(getStringFromWasm0(arg1, arg2));
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        }, arguments); },
        __wbg_getCurrentTexture_344e53f8917b05e0: function() { return handleError(function (arg0) {
            const ret = arg0.getCurrentTexture();
            return ret;
        }, arguments); },
        __wbg_getGamepads_5be880521b3ecfaa: function() { return handleError(function (arg0) {
            const ret = arg0.getGamepads();
            return ret;
        }, arguments); },
        __wbg_getImageData_45c2151e5321bb89: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4) {
            const ret = arg0.getImageData(arg1, arg2, arg3, arg4);
            return ret;
        }, arguments); },
        __wbg_getMappedRange_599c7b47f6342cb6: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.getMappedRange(arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_getPreferredCanvasFormat_1af5deca596e85de: function(arg0) {
            const ret = arg0.getPreferredCanvasFormat();
            return (__wbindgen_enum_GpuTextureFormat.indexOf(ret) + 1 || 96) - 1;
        },
        __wbg_get_0c55869fe53c7d14: function(arg0, arg1) {
            const ret = arg0[arg1 >>> 0];
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_get_2080c49015e35254: function() { return handleError(function (arg0, arg1) {
            const ret = Reflect.get(arg0, arg1);
            return ret;
        }, arguments); },
        __wbg_get_d7176cfb76d71114: function(arg0, arg1) {
            const ret = arg0[arg1 >>> 0];
            return ret;
        },
        __wbg_get_unchecked_e6325ad374eff861: function(arg0, arg1) {
            const ret = arg0[arg1 >>> 0];
            return ret;
        },
        __wbg_gpu_e272e5d759d131d3: function(arg0) {
            const ret = arg0.gpu;
            return ret;
        },
        __wbg_has_dc80aa6186153231: function(arg0, arg1, arg2) {
            const ret = arg0.has(getStringFromWasm0(arg1, arg2));
            return ret;
        },
        __wbg_height_a587c99454238459: function(arg0) {
            const ret = arg0.height;
            return ret;
        },
        __wbg_height_ac6f1c3f49c13fe2: function(arg0) {
            const ret = arg0.height;
            return ret;
        },
        __wbg_index_f60b39124ad4a7dd: function(arg0) {
            const ret = arg0.index;
            return ret;
        },
        __wbg_instanceof_GpuAdapter_675fb39e47f29cd5: function(arg0) {
            let result;
            try {
                result = arg0 instanceof GPUAdapter;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_GpuCanvasContext_15eb056c751cc680: function(arg0) {
            let result;
            try {
                result = arg0 instanceof GPUCanvasContext;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_instanceof_Window_5cf453f5639aa1a2: function(arg0) {
            let result;
            try {
                result = arg0 instanceof Window;
            } catch (_) {
                result = false;
            }
            const ret = result;
            return ret;
        },
        __wbg_label_10b65b51f15135dd: function(arg0, arg1) {
            const ret = arg1.label;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_length_186163212ffe79c3: function(arg0) {
            const ret = arg0.length;
            return ret;
        },
        __wbg_length_5a8bb8abe1e54e15: function(arg0) {
            const ret = arg0.length;
            return ret;
        },
        __wbg_length_6e9d2869242cabf3: function(arg0) {
            const ret = arg0.length;
            return ret;
        },
        __wbg_length_b03a0fabb109b1e9: function(arg0) {
            const ret = arg0.length;
            return ret;
        },
        __wbg_limits_abc8ed416bd58b7f: function(arg0) {
            const ret = arg0.limits;
            return ret;
        },
        __wbg_mapAsync_f7fe2e4825742580: function(arg0, arg1, arg2, arg3) {
            const ret = arg0.mapAsync(arg1 >>> 0, arg2, arg3);
            return ret;
        },
        __wbg_mapping_6c3a7915decb8fdd: function(arg0) {
            const ret = arg0.mapping;
            return (__wbindgen_enum_GamepadMappingType.indexOf(ret) + 1 || 3) - 1;
        },
        __wbg_mapstream_new: function(arg0) {
            const ret = MapStream.__wrap(arg0);
            return ret;
        },
        __wbg_maxBindGroups_e2c8e975081afa76: function(arg0) {
            const ret = arg0.maxBindGroups;
            return ret;
        },
        __wbg_maxBindingsPerBindGroup_275efff12ccdeb1b: function(arg0) {
            const ret = arg0.maxBindingsPerBindGroup;
            return ret;
        },
        __wbg_maxBufferSize_6f9f2d6fd534e8b1: function(arg0) {
            const ret = arg0.maxBufferSize;
            return ret;
        },
        __wbg_maxColorAttachmentBytesPerSample_c512ac4b3c492cd1: function(arg0) {
            const ret = arg0.maxColorAttachmentBytesPerSample;
            return ret;
        },
        __wbg_maxColorAttachments_c37605f8b6687bbe: function(arg0) {
            const ret = arg0.maxColorAttachments;
            return ret;
        },
        __wbg_maxComputeInvocationsPerWorkgroup_4032960962d67f18: function(arg0) {
            const ret = arg0.maxComputeInvocationsPerWorkgroup;
            return ret;
        },
        __wbg_maxComputeWorkgroupSizeX_908af20a8198e4e8: function(arg0) {
            const ret = arg0.maxComputeWorkgroupSizeX;
            return ret;
        },
        __wbg_maxComputeWorkgroupSizeY_b3652d8b236cdba6: function(arg0) {
            const ret = arg0.maxComputeWorkgroupSizeY;
            return ret;
        },
        __wbg_maxComputeWorkgroupSizeZ_2c01b3e7bd78da03: function(arg0) {
            const ret = arg0.maxComputeWorkgroupSizeZ;
            return ret;
        },
        __wbg_maxComputeWorkgroupStorageSize_633fa9cd024fd1c9: function(arg0) {
            const ret = arg0.maxComputeWorkgroupStorageSize;
            return ret;
        },
        __wbg_maxComputeWorkgroupsPerDimension_f1e98c4fad4c1feb: function(arg0) {
            const ret = arg0.maxComputeWorkgroupsPerDimension;
            return ret;
        },
        __wbg_maxDynamicStorageBuffersPerPipelineLayout_f7f56e8be0e19422: function(arg0) {
            const ret = arg0.maxDynamicStorageBuffersPerPipelineLayout;
            return ret;
        },
        __wbg_maxDynamicUniformBuffersPerPipelineLayout_e04d5ebda3927ec1: function(arg0) {
            const ret = arg0.maxDynamicUniformBuffersPerPipelineLayout;
            return ret;
        },
        __wbg_maxSampledTexturesPerShaderStage_45483cf4cab6346a: function(arg0) {
            const ret = arg0.maxSampledTexturesPerShaderStage;
            return ret;
        },
        __wbg_maxSamplersPerShaderStage_59d6588ff861d07f: function(arg0) {
            const ret = arg0.maxSamplersPerShaderStage;
            return ret;
        },
        __wbg_maxStorageBufferBindingSize_54653537934c0f52: function(arg0) {
            const ret = arg0.maxStorageBufferBindingSize;
            return ret;
        },
        __wbg_maxStorageBuffersPerShaderStage_4ff52d7a543e4117: function(arg0) {
            const ret = arg0.maxStorageBuffersPerShaderStage;
            return ret;
        },
        __wbg_maxStorageTexturesPerShaderStage_20cb9a73e9eed621: function(arg0) {
            const ret = arg0.maxStorageTexturesPerShaderStage;
            return ret;
        },
        __wbg_maxTextureArrayLayers_97c084cacc46d17c: function(arg0) {
            const ret = arg0.maxTextureArrayLayers;
            return ret;
        },
        __wbg_maxTextureDimension1D_c50a14fd8b8fb5db: function(arg0) {
            const ret = arg0.maxTextureDimension1D;
            return ret;
        },
        __wbg_maxTextureDimension2D_a6d9c5a4db4ae6eb: function(arg0) {
            const ret = arg0.maxTextureDimension2D;
            return ret;
        },
        __wbg_maxTextureDimension3D_8d3b6a7b668f1342: function(arg0) {
            const ret = arg0.maxTextureDimension3D;
            return ret;
        },
        __wbg_maxUniformBufferBindingSize_ee95074d61d7b6ee: function(arg0) {
            const ret = arg0.maxUniformBufferBindingSize;
            return ret;
        },
        __wbg_maxUniformBuffersPerShaderStage_5a25d41e64041465: function(arg0) {
            const ret = arg0.maxUniformBuffersPerShaderStage;
            return ret;
        },
        __wbg_maxVertexAttributes_e47b2eebe0faed59: function(arg0) {
            const ret = arg0.maxVertexAttributes;
            return ret;
        },
        __wbg_maxVertexBufferArrayStride_68a069a94ca089eb: function(arg0) {
            const ret = arg0.maxVertexBufferArrayStride;
            return ret;
        },
        __wbg_maxVertexBuffers_50cb1fd2668c2e81: function(arg0) {
            const ret = arg0.maxVertexBuffers;
            return ret;
        },
        __wbg_minStorageBufferOffsetAlignment_c0fb551a08637362: function(arg0) {
            const ret = arg0.minStorageBufferOffsetAlignment;
            return ret;
        },
        __wbg_minUniformBufferOffsetAlignment_d5684347e1f28ff7: function(arg0) {
            const ret = arg0.minUniformBufferOffsetAlignment;
            return ret;
        },
        __wbg_navigator_9641ab32fa612dd1: function(arg0) {
            const ret = arg0.navigator;
            return ret;
        },
        __wbg_navigator_c17f443a6fe5d38d: function(arg0) {
            const ret = arg0.navigator;
            return ret;
        },
        __wbg_new_13de428334042d26: function(arg0) {
            const ret = new Uint8Array(arg0);
            return ret;
        },
        __wbg_new_2bfd0f45e60518b1: function() { return handleError(function (arg0, arg1) {
            const ret = new OffscreenCanvas(arg0 >>> 0, arg1 >>> 0);
            return ret;
        }, arguments); },
        __wbg_new_37eb45aaf5eeb820: function() {
            const ret = new Array();
            return ret;
        },
        __wbg_new_ba40181b3f24ac80: function(arg0, arg1) {
            try {
                var state0 = {a: arg0, b: arg1};
                var cb0 = (arg0, arg1) => {
                    const a = state0.a;
                    state0.a = 0;
                    try {
                        return wasm_bindgen__convert__closures_____invoke__h55343df076cf8f48(a, state0.b, arg0, arg1);
                    } finally {
                        state0.a = a;
                    }
                };
                const ret = new Promise(cb0);
                return ret;
            } finally {
                state0.a = 0;
            }
        },
        __wbg_new_bb74001155cb8ca8: function() {
            const ret = new Error();
            return ret;
        },
        __wbg_new_cd4348290afae586: function() {
            const ret = new Object();
            return ret;
        },
        __wbg_new_from_slice_b8daf545a41c6aa0: function(arg0, arg1) {
            const ret = new Uint8Array(getArrayU8FromWasm0(arg0, arg1));
            return ret;
        },
        __wbg_new_typed_e09da9dae6ee5935: function(arg0, arg1) {
            try {
                var state0 = {a: arg0, b: arg1};
                var cb0 = (arg0, arg1) => {
                    const a = state0.a;
                    state0.a = 0;
                    try {
                        return wasm_bindgen__convert__closures_____invoke__h55343df076cf8f48(a, state0.b, arg0, arg1);
                    } finally {
                        state0.a = a;
                    }
                };
                const ret = new Promise(cb0);
                return ret;
            } finally {
                state0.a = 0;
            }
        },
        __wbg_new_with_byte_offset_and_length_3cd32055a417f095: function(arg0, arg1, arg2) {
            const ret = new Uint8Array(arg0, arg1 >>> 0, arg2 >>> 0);
            return ret;
        },
        __wbg_new_with_opt_readable_stream_f414da7ce6ffdc35: function() { return handleError(function (arg0) {
            const ret = new Response(arg0);
            return ret;
        }, arguments); },
        __wbg_new_with_u8_array_sequence_9cda61cd48ab1b97: function() { return handleError(function (arg0) {
            const ret = new Blob(arg0);
            return ret;
        }, arguments); },
        __wbg_now_043d245551b22f9c: function(arg0) {
            const ret = arg0.now();
            return ret;
        },
        __wbg_of_027eb15371aac932: function(arg0) {
            const ret = Array.of(arg0);
            return ret;
        },
        __wbg_ok_670a05555db5f713: function(arg0) {
            const ret = arg0.ok;
            return ret;
        },
        __wbg_performance_50e6a3f8dc80bbca: function(arg0) {
            const ret = arg0.performance;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_pressed_5508f4e84425b2ee: function(arg0) {
            const ret = arg0.pressed;
            return ret;
        },
        __wbg_prototypesetcall_13162965d1fe7aa3: function(arg0, arg1, arg2) {
            Uint8Array.prototype.set.call(getArrayU8FromWasm0(arg0, arg1), arg2);
        },
        __wbg_push_c9f4893fc209f768: function(arg0, arg1) {
            const ret = arg0.push(arg1);
            return ret;
        },
        __wbg_querySelectorAll_6c1bd81d448fb480: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.querySelectorAll(getStringFromWasm0(arg1, arg2));
            return ret;
        }, arguments); },
        __wbg_queueMicrotask_1e8503a8a690f0a3: function(arg0) {
            const ret = arg0.queueMicrotask;
            return ret;
        },
        __wbg_queueMicrotask_4a1a4d8dd332373b: function(arg0) {
            queueMicrotask(arg0);
        },
        __wbg_queue_0539ef8a48f16a20: function(arg0) {
            const ret = arg0.queue;
            return ret;
        },
        __wbg_random_df36b90cd78a7d54: function() {
            const ret = Math.random();
            return ret;
        },
        __wbg_requestAdapter_245da40985c2fdc5: function(arg0, arg1) {
            const ret = arg0.requestAdapter(arg1);
            return ret;
        },
        __wbg_requestAnimationFrame_9ba49d36a19ca83c: function() { return handleError(function (arg0, arg1) {
            const ret = arg0.requestAnimationFrame(arg1);
            return ret;
        }, arguments); },
        __wbg_requestDevice_28434913a23418c4: function(arg0, arg1) {
            const ret = arg0.requestDevice(arg1);
            return ret;
        },
        __wbg_resolveQuerySet_9c9de6862d76dfd5: function(arg0, arg1, arg2, arg3, arg4, arg5) {
            arg0.resolveQuerySet(arg1, arg2 >>> 0, arg3 >>> 0, arg4, arg5 >>> 0);
        },
        __wbg_resolve_dbf78ab4942478b0: function(arg0) {
            const ret = Promise.resolve(arg0);
            return ret;
        },
        __wbg_setBindGroup_47a043c2cce9f4bb: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4, arg5, arg6) {
            arg0.setBindGroup(arg1 >>> 0, arg2, getArrayU32FromWasm0(arg3, arg4), arg5, arg6 >>> 0);
        }, arguments); },
        __wbg_setBindGroup_75cdcd8b6c42d9db: function(arg0, arg1, arg2) {
            arg0.setBindGroup(arg1 >>> 0, arg2);
        },
        __wbg_setBindGroup_8c6b890e83d98e74: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4, arg5, arg6) {
            arg0.setBindGroup(arg1 >>> 0, arg2, getArrayU32FromWasm0(arg3, arg4), arg5, arg6 >>> 0);
        }, arguments); },
        __wbg_setBindGroup_8eb711c6dfdebf55: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4, arg5, arg6) {
            arg0.setBindGroup(arg1 >>> 0, arg2, getArrayU32FromWasm0(arg3, arg4), arg5, arg6 >>> 0);
        }, arguments); },
        __wbg_setBindGroup_bc67abae8c962082: function(arg0, arg1, arg2) {
            arg0.setBindGroup(arg1 >>> 0, arg2);
        },
        __wbg_setBindGroup_e7493a4d990b460a: function(arg0, arg1, arg2) {
            arg0.setBindGroup(arg1 >>> 0, arg2);
        },
        __wbg_setIndexBuffer_45750f80722dfe29: function(arg0, arg1, arg2, arg3, arg4) {
            arg0.setIndexBuffer(arg1, __wbindgen_enum_GpuIndexFormat[arg2], arg3, arg4);
        },
        __wbg_setIndexBuffer_4fb98e6d19bb7f33: function(arg0, arg1, arg2, arg3, arg4) {
            arg0.setIndexBuffer(arg1, __wbindgen_enum_GpuIndexFormat[arg2], arg3, arg4);
        },
        __wbg_setIndexBuffer_7fdf61bb296c38e7: function(arg0, arg1, arg2, arg3) {
            arg0.setIndexBuffer(arg1, __wbindgen_enum_GpuIndexFormat[arg2], arg3);
        },
        __wbg_setIndexBuffer_95971158434a10a7: function(arg0, arg1, arg2, arg3) {
            arg0.setIndexBuffer(arg1, __wbindgen_enum_GpuIndexFormat[arg2], arg3);
        },
        __wbg_setPipeline_0c34cc40ab8d6499: function(arg0, arg1) {
            arg0.setPipeline(arg1);
        },
        __wbg_setPipeline_323a115b52180cad: function(arg0, arg1) {
            arg0.setPipeline(arg1);
        },
        __wbg_setPipeline_828353b16d98c268: function(arg0, arg1) {
            arg0.setPipeline(arg1);
        },
        __wbg_setTimeout_9ef22b48643bd7de: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = arg0.setTimeout(arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_setVertexBuffer_91ef6782778f3ddf: function(arg0, arg1, arg2, arg3) {
            arg0.setVertexBuffer(arg1 >>> 0, arg2, arg3);
        },
        __wbg_setVertexBuffer_cacb505c6d475da2: function(arg0, arg1, arg2, arg3, arg4) {
            arg0.setVertexBuffer(arg1 >>> 0, arg2, arg3, arg4);
        },
        __wbg_setVertexBuffer_e32a2441b1f7bfa3: function(arg0, arg1, arg2, arg3, arg4) {
            arg0.setVertexBuffer(arg1 >>> 0, arg2, arg3, arg4);
        },
        __wbg_setVertexBuffer_f90b4b03dde32ab1: function(arg0, arg1, arg2, arg3) {
            arg0.setVertexBuffer(arg1 >>> 0, arg2, arg3);
        },
        __wbg_set_118fefd528ab0a79: function(arg0, arg1, arg2) {
            arg0.set(arg1, arg2 >>> 0);
        },
        __wbg_set_2793479888329cb6: function() { return handleError(function (arg0, arg1, arg2) {
            const ret = Reflect.set(arg0, arg1, arg2);
            return ret;
        }, arguments); },
        __wbg_set_59dc36dce85e2698: function(arg0, arg1, arg2) {
            arg0.set(getArrayF64FromWasm0(arg1, arg2));
        },
        __wbg_set_a_a2fe9b7fbde10ee2: function(arg0, arg1) {
            arg0.a = arg1;
        },
        __wbg_set_access_2061b1f73548a9eb: function(arg0, arg1) {
            arg0.access = __wbindgen_enum_GpuStorageTextureAccess[arg1];
        },
        __wbg_set_address_mode_u_4373979148409ed4: function(arg0, arg1) {
            arg0.addressModeU = __wbindgen_enum_GpuAddressMode[arg1];
        },
        __wbg_set_address_mode_v_c69316187f9ce911: function(arg0, arg1) {
            arg0.addressModeV = __wbindgen_enum_GpuAddressMode[arg1];
        },
        __wbg_set_address_mode_w_6d7c3810fca3af4e: function(arg0, arg1) {
            arg0.addressModeW = __wbindgen_enum_GpuAddressMode[arg1];
        },
        __wbg_set_alpha_26de83866a2b6365: function(arg0, arg1) {
            arg0.alpha = arg1;
        },
        __wbg_set_alpha_mode_6ad30139e5f65145: function(arg0, arg1) {
            arg0.alphaMode = __wbindgen_enum_GpuCanvasAlphaMode[arg1];
        },
        __wbg_set_alpha_to_coverage_enabled_07625a7db710034d: function(arg0, arg1) {
            arg0.alphaToCoverageEnabled = arg1 !== 0;
        },
        __wbg_set_array_layer_count_2a33a637467b3dc5: function(arg0, arg1) {
            arg0.arrayLayerCount = arg1 >>> 0;
        },
        __wbg_set_array_stride_5658ff806f55d526: function(arg0, arg1) {
            arg0.arrayStride = arg1;
        },
        __wbg_set_aspect_a6e567de4d40bd2b: function(arg0, arg1) {
            arg0.aspect = __wbindgen_enum_GpuTextureAspect[arg1];
        },
        __wbg_set_attributes_7b8cf62c4e907fd6: function(arg0, arg1) {
            arg0.attributes = arg1;
        },
        __wbg_set_b_7924cf2425565e31: function(arg0, arg1) {
            arg0.b = arg1;
        },
        __wbg_set_base_array_layer_bd21f5ed0d70ab50: function(arg0, arg1) {
            arg0.baseArrayLayer = arg1 >>> 0;
        },
        __wbg_set_base_mip_level_a00ab03f906f95a5: function(arg0, arg1) {
            arg0.baseMipLevel = arg1 >>> 0;
        },
        __wbg_set_beginning_of_pass_write_index_e1a4f6003c04887d: function(arg0, arg1) {
            arg0.beginningOfPassWriteIndex = arg1 >>> 0;
        },
        __wbg_set_beginning_of_pass_write_index_e748af3d3d84cee7: function(arg0, arg1) {
            arg0.beginningOfPassWriteIndex = arg1 >>> 0;
        },
        __wbg_set_bind_group_layouts_0b6f0ad5823d8453: function(arg0, arg1) {
            arg0.bindGroupLayouts = arg1;
        },
        __wbg_set_binding_8cfbfa8e760f9b2c: function(arg0, arg1) {
            arg0.binding = arg1 >>> 0;
        },
        __wbg_set_binding_ac34fbe91ef6a36c: function(arg0, arg1) {
            arg0.binding = arg1 >>> 0;
        },
        __wbg_set_blend_eb90aa676d095d87: function(arg0, arg1) {
            arg0.blend = arg1;
        },
        __wbg_set_buffer_0a8fd026232e87da: function(arg0, arg1) {
            arg0.buffer = arg1;
        },
        __wbg_set_buffer_1a7450116c46ac9e: function(arg0, arg1) {
            arg0.buffer = arg1;
        },
        __wbg_set_buffers_359c884f45bdbfcf: function(arg0, arg1) {
            arg0.buffers = arg1;
        },
        __wbg_set_bytes_per_row_8a81732c11c70bfc: function(arg0, arg1) {
            arg0.bytesPerRow = arg1 >>> 0;
        },
        __wbg_set_clear_value_51a250f26b225164: function(arg0, arg1) {
            arg0.clearValue = arg1;
        },
        __wbg_set_code_3d00af090aa70700: function(arg0, arg1, arg2) {
            arg0.code = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_color_8ce146e0d257f5f4: function(arg0, arg1) {
            arg0.color = arg1;
        },
        __wbg_set_color_attachments_0fcc0288331a58e8: function(arg0, arg1) {
            arg0.colorAttachments = arg1;
        },
        __wbg_set_color_formats_a2ae0538fde0f576: function(arg0, arg1) {
            arg0.colorFormats = arg1;
        },
        __wbg_set_compare_2accbc5ff571220f: function(arg0, arg1) {
            arg0.compare = __wbindgen_enum_GpuCompareFunction[arg1];
        },
        __wbg_set_compare_7f142d5ffd23d31b: function(arg0, arg1) {
            arg0.compare = __wbindgen_enum_GpuCompareFunction[arg1];
        },
        __wbg_set_compute_0cb80e20d7da1f6b: function(arg0, arg1) {
            arg0.compute = arg1;
        },
        __wbg_set_count_68f54de7ae4f98e4: function(arg0, arg1) {
            arg0.count = arg1 >>> 0;
        },
        __wbg_set_count_953008295f357f26: function(arg0, arg1) {
            arg0.count = arg1 >>> 0;
        },
        __wbg_set_cull_mode_6115d51ba799f9ee: function(arg0, arg1) {
            arg0.cullMode = __wbindgen_enum_GpuCullMode[arg1];
        },
        __wbg_set_d0e2abd6ed08e04c: function(arg0, arg1, arg2) {
            arg0.set(getArrayF32FromWasm0(arg1, arg2));
        },
        __wbg_set_depth_bias_8acb13bf57c15d7a: function(arg0, arg1) {
            arg0.depthBias = arg1;
        },
        __wbg_set_depth_bias_clamp_38591040fa630418: function(arg0, arg1) {
            arg0.depthBiasClamp = arg1;
        },
        __wbg_set_depth_bias_slope_scale_6244c39ba59b4bc8: function(arg0, arg1) {
            arg0.depthBiasSlopeScale = arg1;
        },
        __wbg_set_depth_clear_value_2d2b8e052076757b: function(arg0, arg1) {
            arg0.depthClearValue = arg1;
        },
        __wbg_set_depth_compare_a8eaa5678a6e7593: function(arg0, arg1) {
            arg0.depthCompare = __wbindgen_enum_GpuCompareFunction[arg1];
        },
        __wbg_set_depth_fail_op_7d304c5796a1098e: function(arg0, arg1) {
            arg0.depthFailOp = __wbindgen_enum_GpuStencilOperation[arg1];
        },
        __wbg_set_depth_load_op_142f6288ff0d982f: function(arg0, arg1) {
            arg0.depthLoadOp = __wbindgen_enum_GpuLoadOp[arg1];
        },
        __wbg_set_depth_or_array_layers_bfe8d1c1368758ef: function(arg0, arg1) {
            arg0.depthOrArrayLayers = arg1 >>> 0;
        },
        __wbg_set_depth_read_only_5b4e0631a340444e: function(arg0, arg1) {
            arg0.depthReadOnly = arg1 !== 0;
        },
        __wbg_set_depth_read_only_fbc0ae97fcf4eefb: function(arg0, arg1) {
            arg0.depthReadOnly = arg1 !== 0;
        },
        __wbg_set_depth_stencil_9f037d75243795b7: function(arg0, arg1) {
            arg0.depthStencil = arg1;
        },
        __wbg_set_depth_stencil_attachment_d4fd688280f32a3d: function(arg0, arg1) {
            arg0.depthStencilAttachment = arg1;
        },
        __wbg_set_depth_stencil_format_9a2bb0238c030437: function(arg0, arg1) {
            arg0.depthStencilFormat = __wbindgen_enum_GpuTextureFormat[arg1];
        },
        __wbg_set_depth_store_op_677b5c0df7b87097: function(arg0, arg1) {
            arg0.depthStoreOp = __wbindgen_enum_GpuStoreOp[arg1];
        },
        __wbg_set_depth_write_enabled_11b8595f8526dea4: function(arg0, arg1) {
            arg0.depthWriteEnabled = arg1 !== 0;
        },
        __wbg_set_device_06d6d4585bfb7bfb: function(arg0, arg1) {
            arg0.device = arg1;
        },
        __wbg_set_dimension_50b9caabd6331d97: function(arg0, arg1) {
            arg0.dimension = __wbindgen_enum_GpuTextureViewDimension[arg1];
        },
        __wbg_set_dimension_55755ad7db8b9c4f: function(arg0, arg1) {
            arg0.dimension = __wbindgen_enum_GpuTextureDimension[arg1];
        },
        __wbg_set_dst_factor_247c0807ea5a5ad5: function(arg0, arg1) {
            arg0.dstFactor = __wbindgen_enum_GpuBlendFactor[arg1];
        },
        __wbg_set_end_of_pass_write_index_2f58fa286c5efaa2: function(arg0, arg1) {
            arg0.endOfPassWriteIndex = arg1 >>> 0;
        },
        __wbg_set_end_of_pass_write_index_c0b62ab28066e40d: function(arg0, arg1) {
            arg0.endOfPassWriteIndex = arg1 >>> 0;
        },
        __wbg_set_entries_39d6a318f29b2989: function(arg0, arg1) {
            arg0.entries = arg1;
        },
        __wbg_set_entries_7111d9fbfec489a7: function(arg0, arg1) {
            arg0.entries = arg1;
        },
        __wbg_set_entry_point_05b199ba20484e3d: function(arg0, arg1, arg2) {
            arg0.entryPoint = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_entry_point_6265d560b1a76650: function(arg0, arg1, arg2) {
            arg0.entryPoint = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_entry_point_844041c7984f3311: function(arg0, arg1, arg2) {
            arg0.entryPoint = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_fail_op_5fcf06fcc904d8ef: function(arg0, arg1) {
            arg0.failOp = __wbindgen_enum_GpuStencilOperation[arg1];
        },
        __wbg_set_format_2f93e27676d0dddb: function(arg0, arg1) {
            arg0.format = __wbindgen_enum_GpuVertexFormat[arg1];
        },
        __wbg_set_format_5ca11d1f5fb17478: function(arg0, arg1) {
            arg0.format = __wbindgen_enum_GpuTextureFormat[arg1];
        },
        __wbg_set_format_5f73f017a97b6244: function(arg0, arg1) {
            arg0.format = __wbindgen_enum_GpuTextureFormat[arg1];
        },
        __wbg_set_format_7234e43a9ae271ac: function(arg0, arg1) {
            arg0.format = __wbindgen_enum_GpuTextureFormat[arg1];
        },
        __wbg_set_format_b4823a74a8155a57: function(arg0, arg1) {
            arg0.format = __wbindgen_enum_GpuTextureFormat[arg1];
        },
        __wbg_set_format_cdf1e4995d40224a: function(arg0, arg1) {
            arg0.format = __wbindgen_enum_GpuTextureFormat[arg1];
        },
        __wbg_set_format_f5a01179c470dc07: function(arg0, arg1) {
            arg0.format = __wbindgen_enum_GpuTextureFormat[arg1];
        },
        __wbg_set_fragment_8e18f36eeeacbbe5: function(arg0, arg1) {
            arg0.fragment = arg1;
        },
        __wbg_set_front_face_255118ec222bd160: function(arg0, arg1) {
            arg0.frontFace = __wbindgen_enum_GpuFrontFace[arg1];
        },
        __wbg_set_g_bea00a94e7ce3fdb: function(arg0, arg1) {
            arg0.g = arg1;
        },
        __wbg_set_has_dynamic_offset_c320e720e48a7605: function(arg0, arg1) {
            arg0.hasDynamicOffset = arg1 !== 0;
        },
        __wbg_set_height_ae0610d318c3428c: function(arg0, arg1) {
            arg0.height = arg1 >>> 0;
        },
        __wbg_set_height_ae24c2f7d580ae0a: function(arg0, arg1) {
            arg0.height = arg1 >>> 0;
        },
        __wbg_set_height_c2d85b31cc89475f: function(arg0, arg1) {
            arg0.height = arg1 >>> 0;
        },
        __wbg_set_label_0c1b57faf28da68a: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_209d5fbd8b5ed1f0: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_28cd35adef389ec6: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_531708f49e285595: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_5516d7f138289b92: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_67ac6f8fb665b7c2: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_7dc554ae95ff1da5: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_7e44a9e67b290ce6: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_9e5c2550ef2a88df: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_ac15382aa753bb64: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_b7ce58718573bbfa: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_ba49905c889557b6: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_be697f18a1980cb1: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_d1556ad0c6189415: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_e406c39bdc29c002: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_e6d5698ac1ea5e79: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_f7cf6d51f72f98d5: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_label_fcedc76399351d67: function(arg0, arg1, arg2) {
            arg0.label = getStringFromWasm0(arg1, arg2);
        },
        __wbg_set_layout_29fbc08a816773bd: function(arg0, arg1) {
            arg0.layout = arg1;
        },
        __wbg_set_layout_724176d6cd95dd34: function(arg0, arg1) {
            arg0.layout = arg1;
        },
        __wbg_set_layout_f72ee364a9eb7c19: function(arg0, arg1) {
            arg0.layout = arg1;
        },
        __wbg_set_load_op_74ce6ff007ca9a1c: function(arg0, arg1) {
            arg0.loadOp = __wbindgen_enum_GpuLoadOp[arg1];
        },
        __wbg_set_lod_max_clamp_1fc9ffebe5d557d6: function(arg0, arg1) {
            arg0.lodMaxClamp = arg1;
        },
        __wbg_set_lod_min_clamp_dda91bbc5550f263: function(arg0, arg1) {
            arg0.lodMinClamp = arg1;
        },
        __wbg_set_mag_filter_456e72082fbe6c99: function(arg0, arg1) {
            arg0.magFilter = __wbindgen_enum_GpuFilterMode[arg1];
        },
        __wbg_set_mapped_at_creation_9de845439ad6f547: function(arg0, arg1) {
            arg0.mappedAtCreation = arg1 !== 0;
        },
        __wbg_set_mask_6d54863dfb1a561b: function(arg0, arg1) {
            arg0.mask = arg1 >>> 0;
        },
        __wbg_set_max_anisotropy_41410a7ff87a33d9: function(arg0, arg1) {
            arg0.maxAnisotropy = arg1;
        },
        __wbg_set_min_binding_size_9c38a3535e596945: function(arg0, arg1) {
            arg0.minBindingSize = arg1;
        },
        __wbg_set_min_filter_d6b3b59e9a8c6a7f: function(arg0, arg1) {
            arg0.minFilter = __wbindgen_enum_GpuFilterMode[arg1];
        },
        __wbg_set_mip_level_3079254a2320fe72: function(arg0, arg1) {
            arg0.mipLevel = arg1 >>> 0;
        },
        __wbg_set_mip_level_count_5be5dc9e911edda1: function(arg0, arg1) {
            arg0.mipLevelCount = arg1 >>> 0;
        },
        __wbg_set_mip_level_count_add44a42f51b21f7: function(arg0, arg1) {
            arg0.mipLevelCount = arg1 >>> 0;
        },
        __wbg_set_mipmap_filter_f1d72245f5ce205a: function(arg0, arg1) {
            arg0.mipmapFilter = __wbindgen_enum_GpuMipmapFilterMode[arg1];
        },
        __wbg_set_module_ba991d9c44414be0: function(arg0, arg1) {
            arg0.module = arg1;
        },
        __wbg_set_module_cef056655b7e27b1: function(arg0, arg1) {
            arg0.module = arg1;
        },
        __wbg_set_module_d0707e6ea19db621: function(arg0, arg1) {
            arg0.module = arg1;
        },
        __wbg_set_multisample_63bc1410fb43c639: function(arg0, arg1) {
            arg0.multisample = arg1;
        },
        __wbg_set_multisampled_52f4b88580119f56: function(arg0, arg1) {
            arg0.multisampled = arg1 !== 0;
        },
        __wbg_set_offset_77e5b7fafaa1fa03: function(arg0, arg1) {
            arg0.offset = arg1;
        },
        __wbg_set_offset_85286b3f7cf5b516: function(arg0, arg1) {
            arg0.offset = arg1;
        },
        __wbg_set_offset_ad470ed410a87932: function(arg0, arg1) {
            arg0.offset = arg1;
        },
        __wbg_set_operation_f787124637b0bfcf: function(arg0, arg1) {
            arg0.operation = __wbindgen_enum_GpuBlendOperation[arg1];
        },
        __wbg_set_origin_41f56a69e34fbc0d: function(arg0, arg1) {
            arg0.origin = arg1;
        },
        __wbg_set_pass_op_8e176cc1285b76eb: function(arg0, arg1) {
            arg0.passOp = __wbindgen_enum_GpuStencilOperation[arg1];
        },
        __wbg_set_power_preference_37966403f91dd49f: function(arg0, arg1) {
            arg0.powerPreference = __wbindgen_enum_GpuPowerPreference[arg1];
        },
        __wbg_set_primitive_903955dac70bf43a: function(arg0, arg1) {
            arg0.primitive = arg1;
        },
        __wbg_set_query_set_1ed2d9a5fb6254ed: function(arg0, arg1) {
            arg0.querySet = arg1;
        },
        __wbg_set_query_set_77319efe05bfc1c4: function(arg0, arg1) {
            arg0.querySet = arg1;
        },
        __wbg_set_r_1df1e4e7089c8620: function(arg0, arg1) {
            arg0.r = arg1;
        },
        __wbg_set_required_features_7df3d73afd128d00: function(arg0, arg1) {
            arg0.requiredFeatures = arg1;
        },
        __wbg_set_resolve_target_d218ff9374745b78: function(arg0, arg1) {
            arg0.resolveTarget = arg1;
        },
        __wbg_set_resource_0d578a8b981e6b76: function(arg0, arg1) {
            arg0.resource = arg1;
        },
        __wbg_set_rows_per_image_683f73cb7b12ca30: function(arg0, arg1) {
            arg0.rowsPerImage = arg1 >>> 0;
        },
        __wbg_set_sample_count_bd3916d0c0db9bfa: function(arg0, arg1) {
            arg0.sampleCount = arg1 >>> 0;
        },
        __wbg_set_sample_count_c172b343cf3d0beb: function(arg0, arg1) {
            arg0.sampleCount = arg1 >>> 0;
        },
        __wbg_set_sample_type_7825e985cb9afbfb: function(arg0, arg1) {
            arg0.sampleType = __wbindgen_enum_GpuTextureSampleType[arg1];
        },
        __wbg_set_sampler_a7dc6d753003f3ba: function(arg0, arg1) {
            arg0.sampler = arg1;
        },
        __wbg_set_shader_location_bdd41af4f7a1ce14: function(arg0, arg1) {
            arg0.shaderLocation = arg1 >>> 0;
        },
        __wbg_set_size_9a9f87ca300f7378: function(arg0, arg1) {
            arg0.size = arg1;
        },
        __wbg_set_size_cd7d631653ef3fd8: function(arg0, arg1) {
            arg0.size = arg1;
        },
        __wbg_set_size_e6610cae1a99e379: function(arg0, arg1) {
            arg0.size = arg1;
        },
        __wbg_set_src_factor_1ecefc17b203ae2a: function(arg0, arg1) {
            arg0.srcFactor = __wbindgen_enum_GpuBlendFactor[arg1];
        },
        __wbg_set_stencil_back_9bf1e9c174e72029: function(arg0, arg1) {
            arg0.stencilBack = arg1;
        },
        __wbg_set_stencil_clear_value_3ca279d87d805eaf: function(arg0, arg1) {
            arg0.stencilClearValue = arg1 >>> 0;
        },
        __wbg_set_stencil_front_dff94b71535c2b51: function(arg0, arg1) {
            arg0.stencilFront = arg1;
        },
        __wbg_set_stencil_load_op_186b5d2dcbb2e4c4: function(arg0, arg1) {
            arg0.stencilLoadOp = __wbindgen_enum_GpuLoadOp[arg1];
        },
        __wbg_set_stencil_read_mask_d06407ece83bacf0: function(arg0, arg1) {
            arg0.stencilReadMask = arg1 >>> 0;
        },
        __wbg_set_stencil_read_only_069cf5994323455c: function(arg0, arg1) {
            arg0.stencilReadOnly = arg1 !== 0;
        },
        __wbg_set_stencil_read_only_7f4a03538dfa4ff4: function(arg0, arg1) {
            arg0.stencilReadOnly = arg1 !== 0;
        },
        __wbg_set_stencil_store_op_1d9f3cddd04a45cd: function(arg0, arg1) {
            arg0.stencilStoreOp = __wbindgen_enum_GpuStoreOp[arg1];
        },
        __wbg_set_stencil_write_mask_e356cc4a4e9ed7a5: function(arg0, arg1) {
            arg0.stencilWriteMask = arg1 >>> 0;
        },
        __wbg_set_step_mode_e89016b848f48dcf: function(arg0, arg1) {
            arg0.stepMode = __wbindgen_enum_GpuVertexStepMode[arg1];
        },
        __wbg_set_storage_texture_e3766fe10229186f: function(arg0, arg1) {
            arg0.storageTexture = arg1;
        },
        __wbg_set_store_op_3400132f94199c14: function(arg0, arg1) {
            arg0.storeOp = __wbindgen_enum_GpuStoreOp[arg1];
        },
        __wbg_set_strip_index_format_c87df8d86831127c: function(arg0, arg1) {
            arg0.stripIndexFormat = __wbindgen_enum_GpuIndexFormat[arg1];
        },
        __wbg_set_targets_818e8cf79855dba2: function(arg0, arg1) {
            arg0.targets = arg1;
        },
        __wbg_set_texture_4fe6a3db6be5546f: function(arg0, arg1) {
            arg0.texture = arg1;
        },
        __wbg_set_texture_d6c48b3b60ac8e22: function(arg0, arg1) {
            arg0.texture = arg1;
        },
        __wbg_set_timestamp_writes_2b2e135c7bc5d911: function(arg0, arg1) {
            arg0.timestampWrites = arg1;
        },
        __wbg_set_timestamp_writes_2b88ccb5929e7ed0: function(arg0, arg1) {
            arg0.timestampWrites = arg1;
        },
        __wbg_set_topology_f8c64f2f9f18a167: function(arg0, arg1) {
            arg0.topology = __wbindgen_enum_GpuPrimitiveTopology[arg1];
        },
        __wbg_set_type_a4cc3b0194f88912: function(arg0, arg1) {
            arg0.type = __wbindgen_enum_GpuBufferBindingType[arg1];
        },
        __wbg_set_type_e38e1b3801f343d9: function(arg0, arg1) {
            arg0.type = __wbindgen_enum_GpuQueryType[arg1];
        },
        __wbg_set_type_ff5cb00f71320dd0: function(arg0, arg1) {
            arg0.type = __wbindgen_enum_GpuSamplerBindingType[arg1];
        },
        __wbg_set_usage_5a616231546f7624: function(arg0, arg1) {
            arg0.usage = arg1 >>> 0;
        },
        __wbg_set_usage_a599c7f524cb92f1: function(arg0, arg1) {
            arg0.usage = arg1 >>> 0;
        },
        __wbg_set_usage_bb0af4b4f325377f: function(arg0, arg1) {
            arg0.usage = arg1 >>> 0;
        },
        __wbg_set_usage_c2ac6c72a4dafcb6: function(arg0, arg1) {
            arg0.usage = arg1 >>> 0;
        },
        __wbg_set_vertex_8646a39b6b4713eb: function(arg0, arg1) {
            arg0.vertex = arg1;
        },
        __wbg_set_view_2286a6551059eaf3: function(arg0, arg1) {
            arg0.view = arg1;
        },
        __wbg_set_view_8c7b97aec99cab68: function(arg0, arg1) {
            arg0.view = arg1;
        },
        __wbg_set_view_dimension_b16c83c333dfb847: function(arg0, arg1) {
            arg0.viewDimension = __wbindgen_enum_GpuTextureViewDimension[arg1];
        },
        __wbg_set_view_dimension_b56dc785ccf59835: function(arg0, arg1) {
            arg0.viewDimension = __wbindgen_enum_GpuTextureViewDimension[arg1];
        },
        __wbg_set_view_formats_649a861defdbe509: function(arg0, arg1) {
            arg0.viewFormats = arg1;
        },
        __wbg_set_view_formats_bd5c41cebc567c8e: function(arg0, arg1) {
            arg0.viewFormats = arg1;
        },
        __wbg_set_visibility_8ce4060216b4c58b: function(arg0, arg1) {
            arg0.visibility = arg1 >>> 0;
        },
        __wbg_set_width_5f89a551b5472887: function(arg0, arg1) {
            arg0.width = arg1 >>> 0;
        },
        __wbg_set_width_ca327e026b4a017f: function(arg0, arg1) {
            arg0.width = arg1 >>> 0;
        },
        __wbg_set_width_eb3001e1dcabb909: function(arg0, arg1) {
            arg0.width = arg1 >>> 0;
        },
        __wbg_set_write_mask_ee4cc241ef708271: function(arg0, arg1) {
            arg0.writeMask = arg1 >>> 0;
        },
        __wbg_set_x_9b66dc398eede256: function(arg0, arg1) {
            arg0.x = arg1 >>> 0;
        },
        __wbg_set_y_363cc3489d9a4042: function(arg0, arg1) {
            arg0.y = arg1 >>> 0;
        },
        __wbg_set_z_1399854e8ba5b997: function(arg0, arg1) {
            arg0.z = arg1 >>> 0;
        },
        __wbg_stack_575c4e0918581b9c: function(arg0, arg1) {
            const ret = arg1.stack;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 1, len1, true);
            getDataViewMemory0().setInt32((arg0 >>> 0) + 4 * 0, ptr1, true);
        },
        __wbg_static_accessor_GLOBAL_THIS_003ee833af9699fc: function() {
            const ret = typeof globalThis === 'undefined' ? undefined : globalThis;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_static_accessor_GLOBAL_e4293fb22cbe77da: function() {
            const ret = typeof global === 'undefined' ? undefined : global;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_static_accessor_SELF_53bb20457401453d: function() {
            const ret = typeof self === 'undefined' ? undefined : self;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_static_accessor_WINDOW_b5e0810bfecb7feb: function() {
            const ret = typeof window === 'undefined' ? undefined : window;
            return isLikeNone(ret) ? 0 : addToExternrefTable0(ret);
        },
        __wbg_status_cb85b6c8d1769fa1: function(arg0) {
            const ret = arg0.status;
            return ret;
        },
        __wbg_stream_c91a2af6c0617ac2: function(arg0) {
            const ret = arg0.stream();
            return ret;
        },
        __wbg_submit_2521bdd9a232bca7: function(arg0, arg1) {
            arg0.submit(arg1);
        },
        __wbg_then_656f253a5dd7d8ea: function(arg0, arg1, arg2) {
            const ret = arg0.then(arg1, arg2);
            return ret;
        },
        __wbg_then_7ede85da03ac5cd0: function(arg0, arg1, arg2) {
            const ret = arg0.then(arg1, arg2);
            return ret;
        },
        __wbg_then_e3f7f2d365708be8: function(arg0, arg1) {
            const ret = arg0.then(arg1);
            return ret;
        },
        __wbg_trafficfleet_new: function(arg0) {
            const ret = TrafficFleet.__wrap(arg0);
            return ret;
        },
        __wbg_trafficvehicle_new: function(arg0) {
            const ret = TrafficVehicle.__wrap(arg0);
            return ret;
        },
        __wbg_unmap_815a075fd850cb73: function(arg0) {
            arg0.unmap();
        },
        __wbg_value_6c3df9cc1c6b6185: function(arg0) {
            const ret = arg0.value;
            return ret;
        },
        __wbg_width_babc5dc7654771b1: function(arg0) {
            const ret = arg0.width;
            return ret;
        },
        __wbg_width_f84552448726a9a9: function(arg0) {
            const ret = arg0.width;
            return ret;
        },
        __wbg_writeBuffer_84ea7d33c38cd405: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4, arg5) {
            arg0.writeBuffer(arg1, arg2, arg3, arg4, arg5);
        }, arguments); },
        __wbg_writeTexture_4df93f85c24828ef: function() { return handleError(function (arg0, arg1, arg2, arg3, arg4) {
            arg0.writeTexture(arg1, arg2, arg3, arg4);
        }, arguments); },
        __wbindgen_generic_0000000000000001: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [Externref], shim_idx: 570, ret: Unit, inner_ret: Some(Unit) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen__convert__closures_____invoke__h600cd36f015621bb);
            return ret;
        },
        __wbindgen_generic_0000000000000002: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [Externref], shim_idx: 600, ret: Result(Unit), inner_ret: Some(Result(Unit)) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen__convert__closures_____invoke__h66b7bfee23e2e887);
            return ret;
        },
        __wbindgen_generic_0000000000000003: function(arg0, arg1) {
            // Cast intrinsic for `Closure(Closure { owned: true, function: Function { arguments: [F64], shim_idx: 55, ret: Unit, inner_ret: Some(Unit) }, mutable: true }) -> Externref`.
            const ret = makeMutClosure(arg0, arg1, wasm_bindgen__convert__closures_____invoke__h964a0841796975c7);
            return ret;
        },
        __wbindgen_generic_0000000000000004: function(arg0) {
            // Cast intrinsic for `F64 -> Externref`.
            const ret = arg0;
            return ret;
        },
        __wbindgen_generic_0000000000000005: function(arg0, arg1) {
            // Cast intrinsic for `Ref(Slice(U8)) -> NamedExternref("Uint8Array")`.
            const ret = getArrayU8FromWasm0(arg0, arg1);
            return ret;
        },
        __wbindgen_generic_0000000000000006: function(arg0, arg1) {
            // Cast intrinsic for `Ref(String) -> Externref`.
            const ret = getStringFromWasm0(arg0, arg1);
            return ret;
        },
        __wbindgen_init_externref_table: function() {
            const table = wasm.__wbindgen_externrefs;
            table.set(0, undefined);
            table.set(1024, undefined);
            table.set(1025, null);
            table.set(1026, true);
            table.set(1027, false);
        },
    };
    return {
        __proto__: null,
        "./shutoko_rs_bg.js": import0,
    };
}

function wasm_bindgen__convert__closures_____invoke__h600cd36f015621bb(arg0, arg1, arg2) {
    wasm.wasm_bindgen__convert__closures_____invoke__h600cd36f015621bb(arg0, arg1, arg2);
}

function wasm_bindgen__convert__closures_____invoke__h66b7bfee23e2e887(arg0, arg1, arg2) {
    const ret = wasm.wasm_bindgen__convert__closures_____invoke__h66b7bfee23e2e887(arg0, arg1, arg2);
    if (ret[1]) {
        throw takeFromExternrefTable0(ret[0]);
    }
}

function wasm_bindgen__convert__closures_____invoke__h55343df076cf8f48(arg0, arg1, arg2, arg3) {
    wasm.wasm_bindgen__convert__closures_____invoke__h55343df076cf8f48(arg0, arg1, arg2, arg3);
}

function wasm_bindgen__convert__closures_____invoke__h964a0841796975c7(arg0, arg1, arg2) {
    wasm.wasm_bindgen__convert__closures_____invoke__h964a0841796975c7(arg0, arg1, arg2);
}


const __wbindgen_enum_GamepadMappingType = ["", "standard"];


const __wbindgen_enum_GpuAddressMode = ["clamp-to-edge", "repeat", "mirror-repeat"];


const __wbindgen_enum_GpuBlendFactor = ["zero", "one", "src", "one-minus-src", "src-alpha", "one-minus-src-alpha", "dst", "one-minus-dst", "dst-alpha", "one-minus-dst-alpha", "src-alpha-saturated", "constant", "one-minus-constant", "src1", "one-minus-src1", "src1-alpha", "one-minus-src1-alpha"];


const __wbindgen_enum_GpuBlendOperation = ["add", "subtract", "reverse-subtract", "min", "max"];


const __wbindgen_enum_GpuBufferBindingType = ["uniform", "storage", "read-only-storage"];


const __wbindgen_enum_GpuCanvasAlphaMode = ["opaque", "premultiplied"];


const __wbindgen_enum_GpuCompareFunction = ["never", "less", "equal", "less-equal", "greater", "not-equal", "greater-equal", "always"];


const __wbindgen_enum_GpuCullMode = ["none", "front", "back"];


const __wbindgen_enum_GpuFilterMode = ["nearest", "linear"];


const __wbindgen_enum_GpuFrontFace = ["ccw", "cw"];


const __wbindgen_enum_GpuIndexFormat = ["uint16", "uint32"];


const __wbindgen_enum_GpuLoadOp = ["load", "clear"];


const __wbindgen_enum_GpuMipmapFilterMode = ["nearest", "linear"];


const __wbindgen_enum_GpuPowerPreference = ["low-power", "high-performance"];


const __wbindgen_enum_GpuPrimitiveTopology = ["point-list", "line-list", "line-strip", "triangle-list", "triangle-strip"];


const __wbindgen_enum_GpuQueryType = ["occlusion", "timestamp"];


const __wbindgen_enum_GpuSamplerBindingType = ["filtering", "non-filtering", "comparison"];


const __wbindgen_enum_GpuStencilOperation = ["keep", "zero", "replace", "invert", "increment-clamp", "decrement-clamp", "increment-wrap", "decrement-wrap"];


const __wbindgen_enum_GpuStorageTextureAccess = ["write-only", "read-only", "read-write"];


const __wbindgen_enum_GpuStoreOp = ["store", "discard"];


const __wbindgen_enum_GpuTextureAspect = ["all", "stencil-only", "depth-only"];


const __wbindgen_enum_GpuTextureDimension = ["1d", "2d", "3d"];


const __wbindgen_enum_GpuTextureFormat = ["r8unorm", "r8snorm", "r8uint", "r8sint", "r16uint", "r16sint", "r16float", "rg8unorm", "rg8snorm", "rg8uint", "rg8sint", "r32uint", "r32sint", "r32float", "rg16uint", "rg16sint", "rg16float", "rgba8unorm", "rgba8unorm-srgb", "rgba8snorm", "rgba8uint", "rgba8sint", "bgra8unorm", "bgra8unorm-srgb", "rgb9e5ufloat", "rgb10a2uint", "rgb10a2unorm", "rg11b10ufloat", "rg32uint", "rg32sint", "rg32float", "rgba16uint", "rgba16sint", "rgba16float", "rgba32uint", "rgba32sint", "rgba32float", "stencil8", "depth16unorm", "depth24plus", "depth24plus-stencil8", "depth32float", "depth32float-stencil8", "bc1-rgba-unorm", "bc1-rgba-unorm-srgb", "bc2-rgba-unorm", "bc2-rgba-unorm-srgb", "bc3-rgba-unorm", "bc3-rgba-unorm-srgb", "bc4-r-unorm", "bc4-r-snorm", "bc5-rg-unorm", "bc5-rg-snorm", "bc6h-rgb-ufloat", "bc6h-rgb-float", "bc7-rgba-unorm", "bc7-rgba-unorm-srgb", "etc2-rgb8unorm", "etc2-rgb8unorm-srgb", "etc2-rgb8a1unorm", "etc2-rgb8a1unorm-srgb", "etc2-rgba8unorm", "etc2-rgba8unorm-srgb", "eac-r11unorm", "eac-r11snorm", "eac-rg11unorm", "eac-rg11snorm", "astc-4x4-unorm", "astc-4x4-unorm-srgb", "astc-5x4-unorm", "astc-5x4-unorm-srgb", "astc-5x5-unorm", "astc-5x5-unorm-srgb", "astc-6x5-unorm", "astc-6x5-unorm-srgb", "astc-6x6-unorm", "astc-6x6-unorm-srgb", "astc-8x5-unorm", "astc-8x5-unorm-srgb", "astc-8x6-unorm", "astc-8x6-unorm-srgb", "astc-8x8-unorm", "astc-8x8-unorm-srgb", "astc-10x5-unorm", "astc-10x5-unorm-srgb", "astc-10x6-unorm", "astc-10x6-unorm-srgb", "astc-10x8-unorm", "astc-10x8-unorm-srgb", "astc-10x10-unorm", "astc-10x10-unorm-srgb", "astc-12x10-unorm", "astc-12x10-unorm-srgb", "astc-12x12-unorm", "astc-12x12-unorm-srgb"];


const __wbindgen_enum_GpuTextureSampleType = ["float", "unfilterable-float", "depth", "sint", "uint"];


const __wbindgen_enum_GpuTextureViewDimension = ["1d", "2d", "2d-array", "cube", "cube-array", "3d"];


const __wbindgen_enum_GpuVertexFormat = ["uint8", "uint8x2", "uint8x4", "sint8", "sint8x2", "sint8x4", "unorm8", "unorm8x2", "unorm8x4", "snorm8", "snorm8x2", "snorm8x4", "uint16", "uint16x2", "uint16x4", "sint16", "sint16x2", "sint16x4", "unorm16", "unorm16x2", "unorm16x4", "snorm16", "snorm16x2", "snorm16x4", "float16", "float16x2", "float16x4", "float32", "float32x2", "float32x3", "float32x4", "uint32", "uint32x2", "uint32x3", "uint32x4", "sint32", "sint32x2", "sint32x3", "sint32x4", "unorm10-10-10-2", "unorm8x4-bgra"];


const __wbindgen_enum_GpuVertexStepMode = ["vertex", "instance"];
const CarAssetsFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_carassets_free(ptr, 1));
const CarBuildFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_carbuild_free(ptr, 1));
const CarParsedFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_carparsed_free(ptr, 1));
const DriverParsedFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_driverparsed_free(ptr, 1));
const EngineFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_engine_free(ptr, 1));
const GamepadControlsFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_gamepadcontrols_free(ptr, 1));
const MapStreamFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_mapstream_free(ptr, 1));
const TrafficFleetFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_trafficfleet_free(ptr, 1));
const TrafficVehicleFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_trafficvehicle_free(ptr, 1));
const WorldEnvFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_worldenv_free(ptr, 1));

function addToExternrefTable0(obj) {
    const idx = wasm.__externref_table_alloc();
    wasm.__wbindgen_externrefs.set(idx, obj);
    return idx;
}

function _assertClass(instance, klass) {
    if (!(instance instanceof klass)) {
        throw new Error(`expected instance of ${klass.name}`);
    }
}

const CLOSURE_DTORS = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(state => wasm.__wbindgen_destroy_closure(state.a, state.b));

function debugString(val) {
    switch (typeof val) {
        // primitive types
        case 'number':
        case 'boolean':
        case 'undefined':
        return `${val}`;
        case 'string':
        return JSON.stringify(val);
        case 'bigint':
        return `${val}n`;
        case 'symbol':
        return val.description !== undefined
            ? `Symbol(${val.description})`
            : 'Symbol';
        case 'function':
        return typeof val.name === 'string' && val.name !== ''
            ? `Function(${val.name})`
            : 'Function';
        case 'object': {
            if (val === null) {
                return 'null';
            }
            // objects
            if (Array.isArray(val)) {
                return '[' + Array.from(val, debugString).join(', ') + ']';
            }
            // errors
            if (val instanceof Error) {
                return `${val.name}: ${val.message}\n${val.stack}`;
            }

            const toStringOutput = toString.call(val);
            // Test for built-in
            const className = /\[object ([^\]]+)\]/.exec(toStringOutput)?.[1];

            // Failed to match the standard '[object ClassName]'
            if (className === undefined) {
                return toStringOutput;
            }
            if (className === 'Object') {
                // we're a user defined class or Object
                // JSON.stringify avoids problems with cycles, and is generally much
                // easier than looping through ownProperties of `val`.
                try {
                    return 'Object(' + JSON.stringify(val) + ')';
                } catch (_) {
                    return 'Object';
                }
            }
            // TODO we could test for more things here, like `Set`s and `Map`s.
            return className;
        }
        // Per MDN: 'This list of values is exhaustive.'
        // https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Operators/typeof#description
    }
}

function getArrayF32FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getFloat32ArrayMemory0().subarray(ptr / 4, ptr / 4 + len);
}

function getArrayF64FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getFloat64ArrayMemory0().subarray(ptr / 8, ptr / 8 + len);
}

function getArrayJsValueFromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    const mem = getDataViewMemory0();
    const result = [];
    for (let i = ptr; i < ptr + 4 * len; i += 4) {
        result.push(wasm.__wbindgen_externrefs.get(mem.getUint32(i, true)));
    }
    wasm.__externref_drop_slice(ptr, len);
    return result;
}

function getArrayU32FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint32ArrayMemory0().subarray(ptr / 4, ptr / 4 + len);
}

function getArrayU8FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint8ArrayMemory0().subarray(ptr / 1, ptr / 1 + len);
}

let cachedDataViewMemory0 = null;
function getDataViewMemory0() {
    if (cachedDataViewMemory0 === null || cachedDataViewMemory0.buffer.detached === true || (cachedDataViewMemory0.buffer.detached === undefined && cachedDataViewMemory0.buffer !== wasm.memory.buffer)) {
        cachedDataViewMemory0 = new DataView(wasm.memory.buffer);
    }
    return cachedDataViewMemory0;
}

let cachedFloat32ArrayMemory0 = null;
function getFloat32ArrayMemory0() {
    if (cachedFloat32ArrayMemory0 === null || cachedFloat32ArrayMemory0.byteLength === 0) {
        cachedFloat32ArrayMemory0 = new Float32Array(wasm.memory.buffer);
    }
    return cachedFloat32ArrayMemory0;
}

let cachedFloat64ArrayMemory0 = null;
function getFloat64ArrayMemory0() {
    if (cachedFloat64ArrayMemory0 === null || cachedFloat64ArrayMemory0.byteLength === 0) {
        cachedFloat64ArrayMemory0 = new Float64Array(wasm.memory.buffer);
    }
    return cachedFloat64ArrayMemory0;
}

function getStringFromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return decodeText(getUint8ArrayMemory0().subarray(ptr, ptr + len));
}

let cachedUint32ArrayMemory0 = null;
function getUint32ArrayMemory0() {
    if (cachedUint32ArrayMemory0 === null || cachedUint32ArrayMemory0.byteLength === 0) {
        cachedUint32ArrayMemory0 = new Uint32Array(wasm.memory.buffer);
    }
    return cachedUint32ArrayMemory0;
}

let cachedUint8ArrayMemory0 = null;
function getUint8ArrayMemory0() {
    if (cachedUint8ArrayMemory0 === null || cachedUint8ArrayMemory0.byteLength === 0) {
        cachedUint8ArrayMemory0 = new Uint8Array(wasm.memory.buffer);
    }
    return cachedUint8ArrayMemory0;
}

function handleError(f, args) {
    try {
        return f.apply(this, args);
    } catch (e) {
        const idx = addToExternrefTable0(e);
        wasm.__wbindgen_exn_store(idx);
    }
}

function isLikeNone(x) {
    return x === undefined || x === null;
}

function makeMutClosure(arg0, arg1, f) {
    const state = { a: arg0, b: arg1, cnt: 1 };
    const real = (...args) => {

        // First up with a closure we increment the internal reference
        // count. This ensures that the Rust closure environment won't
        // be deallocated while we're invoking it.
        state.cnt++;
        const a = state.a;
        state.a = 0;
        try {
            return f(a, state.b, ...args);
        } finally {
            state.a = a;
            real._wbg_cb_unref();
        }
    };
    real._wbg_cb_unref = () => {
        if (--state.cnt === 0) {
            wasm.__wbindgen_destroy_closure(state.a, state.b);
            state.a = 0;
            CLOSURE_DTORS.unregister(state);
        }
    };
    CLOSURE_DTORS.register(real, state, state);
    return real;
}

function passArray32ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 4, 4) >>> 0;
    getUint32ArrayMemory0().set(arg, ptr / 4);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passArray8ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 1, 1) >>> 0;
    getUint8ArrayMemory0().set(arg, ptr / 1);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passArrayF32ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 4, 4) >>> 0;
    getFloat32ArrayMemory0().set(arg, ptr / 4);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passArrayF64ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 8, 8) >>> 0;
    getFloat64ArrayMemory0().set(arg, ptr / 8);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passStringToWasm0(arg, malloc, realloc) {
    if (realloc === undefined) {
        const buf = cachedTextEncoder.encode(arg);
        const ptr = malloc(buf.length, 1) >>> 0;
        getUint8ArrayMemory0().subarray(ptr, ptr + buf.length).set(buf);
        WASM_VECTOR_LEN = buf.length;
        return ptr;
    }

    let len = arg.length;
    let ptr = malloc(len, 1) >>> 0;

    const mem = getUint8ArrayMemory0();

    let offset = 0;

    for (; offset < len; offset++) {
        const code = arg.charCodeAt(offset);
        if (code > 0x7F) break;
        mem[ptr + offset] = code;
    }
    if (offset !== len) {
        if (offset !== 0) {
            arg = arg.slice(offset);
        }
        ptr = realloc(ptr, len, len = offset + arg.length * 3, 1) >>> 0;
        const view = getUint8ArrayMemory0().subarray(ptr + offset, ptr + len);
        const ret = cachedTextEncoder.encodeInto(arg, view);

        offset += ret.written;
        ptr = realloc(ptr, len, offset, 1) >>> 0;
    }

    WASM_VECTOR_LEN = offset;
    return ptr;
}

function takeFromExternrefTable0(idx) {
    const value = wasm.__wbindgen_externrefs.get(idx);
    wasm.__externref_table_dealloc(idx);
    return value;
}

let cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true });
cachedTextDecoder.decode();
const MAX_SAFARI_DECODE_BYTES = 2146435072;
let numBytesDecoded = 0;
function decodeText(bytes) {
    numBytesDecoded += bytes.length;
    if (numBytesDecoded >= MAX_SAFARI_DECODE_BYTES) {
        cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true });
        cachedTextDecoder.decode();
        numBytesDecoded = bytes.length;
    }
    return cachedTextDecoder.decode(bytes);
}

const cachedTextEncoder = new TextEncoder();

if (!('encodeInto' in cachedTextEncoder)) {
    cachedTextEncoder.encodeInto = function (arg, view) {
        const buf = cachedTextEncoder.encode(arg);
        view.set(buf);
        return {
            read: arg.length,
            written: buf.length
        };
    };
}

let WASM_VECTOR_LEN = 0;

let wasmModule, wasmInstance, wasm;
function __wbg_finalize_init(instance, module) {
    wasmInstance = instance;
    wasm = instance.exports;
    wasmModule = module;
    cachedDataViewMemory0 = null;
    cachedFloat32ArrayMemory0 = null;
    cachedFloat64ArrayMemory0 = null;
    cachedUint32ArrayMemory0 = null;
    cachedUint8ArrayMemory0 = null;
    wasm.__wbindgen_start();
    return wasm;
}

async function __wbg_load(module, imports) {
    if (typeof Response === 'function' && module instanceof Response) {
        if (!module.ok) {
            throw new Error(`failed to fetch Wasm: ${module.status} ${module.statusText} fetching '${module.url}'`);
        }

        if (typeof WebAssembly.instantiateStreaming === 'function') {
            try {
                return await WebAssembly.instantiateStreaming(module, imports);
            } catch (e) {
                const validResponse = expectedResponseType(module.type);

                if (validResponse && module.headers.get('Content-Type') !== 'application/wasm') {
                    console.warn("`WebAssembly.instantiateStreaming` failed because your server does not serve Wasm with `application/wasm` MIME type. Falling back to `WebAssembly.instantiate` which is slower. Original error:\n", e);

                } else { throw e; }
            }
        }

        const bytes = await module.arrayBuffer();
        return await WebAssembly.instantiate(bytes, imports);
    } else {
        const instance = await WebAssembly.instantiate(module, imports);

        if (instance instanceof WebAssembly.Instance) {
            return { instance, module };
        } else {
            return instance;
        }
    }

    function expectedResponseType(type) {
        switch (type) {
            case 'basic': case 'cors': case 'default': return true;
        }
        return false;
    }
}

function initSync(module) {
    if (wasm !== undefined) return wasm;


    if (module !== undefined) {
        if (Object.getPrototypeOf(module) === Object.prototype) {
            ({module} = module)
        } else {
            console.warn('using deprecated parameters for `initSync()`; pass a single object instead')
        }
    }

    const imports = __wbg_get_imports();
    if (!(module instanceof WebAssembly.Module)) {
        module = new WebAssembly.Module(module);
    }
    const instance = new WebAssembly.Instance(module, imports);
    return __wbg_finalize_init(instance, module);
}

let __wbg_init_promise;
async function __wbg_init(module_or_path) {
    if (wasm !== undefined) return wasm;
    if (__wbg_init_promise === undefined) {
        __wbg_init_promise = __wbg_init_once(module_or_path);
        __wbg_init_promise.catch(() => { __wbg_init_promise = undefined; });
    }
    return __wbg_init_promise;
}

async function __wbg_init_once(module_or_path) {

    if (module_or_path !== undefined) {
        if (Object.getPrototypeOf(module_or_path) === Object.prototype) {
            ({module_or_path} = module_or_path)
        } else {
            console.warn('using deprecated parameters for the initialization function; pass a single object instead')
        }
    }

    if (module_or_path === undefined) {
        module_or_path = new URL('shutoko_rs_bg.wasm', import.meta.url);
    }
    const imports = __wbg_get_imports();

    if (typeof module_or_path === 'string' || (typeof Request === 'function' && module_or_path instanceof Request) || (typeof URL === 'function' && module_or_path instanceof URL)) {
        module_or_path = fetch(module_or_path);
    }

    const { instance, module } = await __wbg_load(await module_or_path, imports);

    return __wbg_finalize_init(instance, module);
}

export { initSync, __wbg_init as default };
