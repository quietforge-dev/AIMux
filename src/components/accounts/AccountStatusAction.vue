<template>
  <el-button
    v-if="mode === 'status'"
    link
    :type="status === 'active' ? 'success' : 'info'"
    :loading="saving"
    @click="activateOrDisable"
  >
    {{ statusText }}
  </el-button>
  <el-button
    v-else-if="status === 'active'"
    link
    type="danger"
    :loading="saving"
    :aria-label="`禁用账号：${accountName}`"
    @click="openDisableDialog"
    >禁用账号</el-button
  >

  <el-dialog
    v-model="disableVisible"
    title="禁用账号"
    width="420px"
    destroy-on-close
    append-to-body
    @closed="disableTarget = undefined"
  >
    <el-form label-width="90px">
      <el-form-item label="账号">
        <span>{{ disableTarget?.name }}</span>
      </el-form-item>
      <el-form-item label="禁用时长">
        <el-radio-group v-model="duration" class="disable-duration-options">
          <el-radio value="permanent">永久禁用</el-radio>
          <el-radio :value="1">1 小时</el-radio>
          <el-radio :value="3">3 小时</el-radio>
          <el-radio :value="12">12 小时</el-radio>
          <el-radio :value="24">1 天</el-radio>
          <el-radio :value="72">3 天</el-radio>
          <el-radio :value="168">7 天</el-radio>
        </el-radio-group>
      </el-form-item>
    </el-form>
    <template #footer>
      <el-button :disabled="saving" @click="disableVisible = false">取消</el-button>
      <el-button type="primary" :loading="saving" @click="confirmDisable">确定</el-button>
    </template>
  </el-dialog>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import { ElMessage } from 'element-plus';
import { accountsApi, type Account } from '../../api/accounts';

const props = withDefaults(
  defineProps<{
    accountId: string;
    accountName: string;
    status: Account['status'];
    disabledUntil?: number | null;
    mode?: 'status' | 'disable';
  }>(),
  { mode: 'status', disabledUntil: null },
);
const emit = defineEmits<{ changed: [] }>();
const disableVisible = ref(false);
const duration = ref<'permanent' | 1 | 3 | 12 | 24 | 72 | 168>(24);
const disableTarget = ref<{ id: string; name: string }>();
const saving = ref(false);

const statusText = computed(() => {
  if (props.status === 'active') return '启用';
  if (props.disabledUntil) return `禁用至 ${new Date(props.disabledUntil).toLocaleString()}`;
  return '永久禁用';
});

const openDisableDialog = () => {
  duration.value = 24;
  disableTarget.value = { id: props.accountId, name: props.accountName };
  disableVisible.value = true;
};

const activateOrDisable = async () => {
  if (props.status === 'active') {
    openDisableDialog();
    return;
  }
  saving.value = true;
  try {
    await accountsApi.setStatus(props.accountId, 'active');
    ElMessage.success('账号已启用');
    emit('changed');
  } catch (error) {
    ElMessage.error(`启用账号失败：${String(error)}`);
  } finally {
    saving.value = false;
  }
};

const confirmDisable = async () => {
  const target = disableTarget.value;
  if (!target) return;

  saving.value = true;
  try {
    const hours = duration.value === 'permanent' ? undefined : duration.value;
    await accountsApi.setStatus(target.id, 'disabled', hours);
    disableVisible.value = false;
    const label = hours && hours >= 24 ? `${hours / 24} 天` : hours ? `${hours} 小时` : '';
    ElMessage.success(label ? `账号已禁用 ${label}` : '账号已永久禁用');
    emit('changed');
  } catch (error) {
    ElMessage.error(`禁用账号失败：${String(error)}`);
  } finally {
    saving.value = false;
  }
};
</script>

<style scoped>
.disable-duration-options {
  display: flex;
  flex-wrap: wrap;
  gap: 0 14px;
}

.disable-duration-options :deep(.el-radio) {
  margin-right: 0;
}
</style>
